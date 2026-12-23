package dev.watchingdot.wd_android

import android.app.*
import android.content.*
import android.os.Build
import androidx.compose.runtime.mutableStateOf
import com.watchingdotmobile.MainActivity
import java.net.HttpURLConnection
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.*

/** One user-started, visible continuity session. No boot or background start. */
class WdMessagingService:Service() {
    companion object {
        private const val CHANNEL="wd.remote.messages"
        private const val ID=19632
        private val wake=AtomicReference<HttpURLConnection?>()
        private val serial=kotlinx.coroutines.sync.Mutex()
        internal val state=mutableStateOf("未开启")
        @Volatile internal var running=false
        private val outbound=java.util.concurrent.atomic.AtomicLong()
        internal fun signal(){outbound.incrementAndGet();wake.getAndSet(null)?.disconnect()}
        internal fun enter(conn:HttpURLConnection){wake.set(conn)}
        internal fun leave(conn:HttpURLConnection){wake.compareAndSet(conn,null)}
        internal fun start(c:Context) {
            check(WdPower.enabled(c) && WdNotificationAccess.mayDeliver(c))
            val intent=Intent(c,WdMessagingService::class.java)
            if(Build.VERSION.SDK_INT>=26)c.startForegroundService(intent) else c.startService(intent)
        }
        internal fun stop(c:Context){c.stopService(Intent(c,WdMessagingService::class.java))}
    }
    private val scope=CoroutineScope(SupervisorJob()+Dispatchers.IO)
    private var job:Job?=null
    private fun status(label:String):Notification {
        val open=PendingIntent.getActivity(this,0,Intent(this,MainActivity::class.java),PendingIntent.FLAG_IMMUTABLE)
        val stop=PendingIntent.getService(this,1,Intent(this,WdMessagingService::class.java).setAction("stop"),PendingIntent.FLAG_IMMUTABLE)
        val b=if(Build.VERSION.SDK_INT>=26)Notification.Builder(this,CHANNEL) else Notification.Builder(this)
        return b.setSmallIcon(android.R.drawable.stat_notify_chat).setContentTitle("WD · 跨设备消息")
            .setContentText(label).setOngoing(true).setOnlyAlertOnce(true).setContentIntent(open)
            .addAction(android.R.drawable.ic_menu_close_clear_cancel,"停止实时同步",stop).build()
    }
    override fun onBind(intent:Intent?)=null
    override fun onStartCommand(intent:Intent?,flags:Int,startId:Int):Int {
        if(intent?.action=="stop"){stopSelf();return START_NOT_STICKY}
        if(job!=null)return START_NOT_STICKY
        val nm=getSystemService(NotificationManager::class.java)
        if(Build.VERSION.SDK_INT>=26)nm.createNotificationChannel(NotificationChannel(CHANNEL,"跨设备消息同步",NotificationManager.IMPORTANCE_LOW))
        if(!nm.areNotificationsEnabled() || (Build.VERSION.SDK_INT>=26 && nm.getNotificationChannel(CHANNEL)?.importance==0)){
            state.value="请先允许同步状态通知";stopSelf();return START_NOT_STICKY
        }
        state.value="正在连接 Big"
        startForeground(ID,status(state.value))
        val ticket=WdPower.ticket(this)
        running=true
        job=scope.launch {
            serial.lock()
            try {
                var delayMs=2000L
                while(isActive && WdNotificationAccess.mayDeliver(this@WdMessagingService)){
                    val generation=outbound.get()
                    try {
                        val app=applicationContext
                        if(WdPower.during(app,ticket){WdClient.sync(app,cap=4,realtime=true)})continue
                        if(!isActive)break
                        onStatus("正在同步消息")
                        WdPower.during(app,ticket){WdClient.awaitChange(app)}
                        delayMs=2000L
                    }catch(e:Exception){
                        if(!isActive)break
                        if(e is WdClient.NotEnrolled || e is WdClient.ScopeDenied ||
                            (e is WdClient.TransportError && e.code in listOf(401,403,404))){
                            state.value=if(e is WdClient.TransportError && e.code==404)"Big 暂不支持实时同步" else "请检查配对与权限"
                            break
                        }
                        if(generation!=outbound.get() && e is java.io.IOException && e !is javax.net.ssl.SSLException)continue
                        onStatus("连接中断，正在重试")
                        delay(delayMs)
                        delayMs=(delayMs*2).coerceAtMost(60000L)
                    }
                }
            }finally{serial.unlock();stopSelf()}
        }
        return START_NOT_STICKY
    }
    private suspend fun onStatus(label:String)=withContext(Dispatchers.Main){
        if(state.value!=label){state.value=label;getSystemService(NotificationManager::class.java).notify(ID,status(label))}
    }
    override fun onDestroy(){
        running=false
        scope.cancel()
        val conn=wake.getAndSet(null)
        if(conn!=null)Thread{conn.disconnect()}.start()
        if(state.value in listOf("正在同步消息","正在连接 Big","连接中断，正在重试"))state.value="未开启"
        stopForeground(STOP_FOREGROUND_REMOVE)
        super.onDestroy()
    }
}