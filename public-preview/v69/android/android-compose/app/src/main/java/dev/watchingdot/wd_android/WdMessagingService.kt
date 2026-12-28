package dev.watchingdot.wd_android

import android.app.*
import android.content.*
import android.os.Build
import androidx.compose.runtime.mutableStateOf
import com.watchingdotmobile.MainActivity
import java.net.HttpURLConnection
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.*

/** User-requested visible session; self-update recovery only for a saved explicit opt-in. */
class WdMessagingService:Service() {
    companion object {
        private const val CHANNEL=WdRealtimeChoice.CHANNEL
        private const val MANUAL="manual"
        private const val RESTORE="package-replaced"
        private const val TOKEN="manual-token"
        private val stopVersion=java.util.concurrent.atomic.AtomicLong()
        private val pendingManual=AtomicReference<String?>()
        // Binder reconstructs strings. Compare content, then atomically consume the stored reference.
        private fun consumeManual(intent:Intent?):Boolean {
            if(intent?.action!=MANUAL)return false
            val expected=pendingManual.get()?:return false
            val supplied=try{intent.getStringExtra(TOKEN)}catch(_:RuntimeException){null}
            return expected==supplied && pendingManual.compareAndSet(expected,null)
        }
        private const val ID=19632
        private val wake=WdWakeGate<HttpURLConnection>()
        private val nudges=kotlinx.coroutines.channels.Channel<Unit>(kotlinx.coroutines.channels.Channel.CONFLATED)
        private val serial=kotlinx.coroutines.sync.Mutex()
        internal val state=mutableStateOf("未开启")
        @Volatile internal var running=false
        internal class WakeChanged:java.io.IOException("Notification queue changed before wake")
        internal fun signal(){wake.signal()?.disconnect();nudges.trySend(Unit)}
        internal fun enter(conn:HttpURLConnection,generation:Long){if(!wake.register(conn,generation))throw WakeChanged()}
        internal fun leave(conn:HttpURLConnection){wake.leave(conn)}
        internal fun ensureCurrent(generation:Long){if(generation!=wake.generation())throw WakeChanged()}
        private suspend fun retryDelay(ms:Long){withTimeoutOrNull(ms){nudges.receive()}}
        private fun launch(c:Context,intent:Intent) {
            if(Build.VERSION.SDK_INT>=26)c.startForegroundService(intent) else c.startService(intent)
        }
        internal fun start(c:Context,gate:WdRealtimeChoice.Gate) {
            if(!WdRealtimeChoice.canStart(gate)){
                if(gate.eligible==false) WdRealtimeChoice.saveRequested(c,false,gate.reason)
                else WdRealtimeChoice.recordIssue(c,gate.reason)
                state.value=gate.reason
                error("Realtime authorization unavailable")
            }
            val token=java.util.UUID.randomUUID().toString()
            check(pendingManual.compareAndSet(null,token)){"Realtime start already requested"}
            try { launch(c,Intent(c,WdMessagingService::class.java).setAction(MANUAL).putExtra(TOKEN,token)) }
            catch(e:Exception) {
                pendingManual.compareAndSet(token,null)
                state.value="系统未允许启动，请在应用前台重试"
                throw e
            }
        }
        internal fun stop(c:Context) {
            stopVersion.incrementAndGet()
            pendingManual.set(null)
            WdRealtimeChoice.saveRequested(c,false)
            c.stopService(Intent(c,WdMessagingService::class.java))
        }
        internal fun recoverAfterPackageReplacement(c:Context) = recover(c,"更新后")
        internal fun recoverVisible(c:Context,visible:()->Boolean) = recover(c,"返回前台时",visible)
        private fun recover(c:Context,reason:String,allowed:()->Boolean={true}) {
            if(!WdRealtimeChoice.requested(c)||running||pendingManual.get()!=null)return
            val eligible=WdRealtimeChoice.eligibility(c)
            if(!WdRealtimeChoice.requested(c)||running||pendingManual.get()!=null)return
            if(eligible==null){
                WdRealtimeChoice.recordIssue(c,reason+"无法读取配对状态；请在设置重新尝试")
                state.value=WdRealtimeChoice.issue(c)
                return
            }
            when(WdRealtimePolicy.replacement(true,eligible)){
                WdRealtimePolicy.Decision.NO_ACTION -> return
                WdRealtimePolicy.Decision.CLEAR_AND_STOP -> {
                    WdRealtimeChoice.saveRequested(c,false,reason+"授权或总开关已不可用")
                    state.value=WdRealtimeChoice.issue(c)
                    return
                }
                WdRealtimePolicy.Decision.START -> try {
                    if(allowed() && WdRealtimeChoice.requested(c)) launch(c,Intent(c,WdMessagingService::class.java).setAction(RESTORE))
                }catch(_:Exception){
                    // Android may deny foreground starts. Keep preference but never loop.
                    WdRealtimeChoice.recordIssue(c,"系统未允许"+reason+"恢复；请在设置重新尝试")
                    state.value=WdRealtimeChoice.issue(c)
                }
            }
        }
        internal fun reconcile(c:Context) {
            if(!WdRealtimeChoice.requested(c)){
                if(!running && WdRealtimeChoice.issue(c).isNotBlank())state.value=WdRealtimeChoice.issue(c)
                return
            }
            if(WdRealtimeChoice.eligibility(c)==false){
                pendingManual.set(null)
                WdRealtimeChoice.saveRequested(c,false,"同步授权已撤回或WD已关闭")
                state.value=WdRealtimeChoice.issue(c)
                if(running)c.stopService(Intent(c,WdMessagingService::class.java))
            }else if(!running && WdRealtimeChoice.issue(c).isNotBlank()){
                state.value=WdRealtimeChoice.issue(c)
            }
        }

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
        // Satisfy the system deadline synchronously even for stale, malformed or stop intents.
        // The generic notification conveys no data and grants no sync privileges.
        val version=stopVersion.get()
        if(job==null){
            try {
                if(Build.VERSION.SDK_INT>=26)getSystemService(NotificationManager::class.java)
                    .createNotificationChannel(NotificationChannel(CHANNEL,"跨设备消息同步",NotificationManager.IMPORTANCE_LOW))
                startForeground(ID,status("正在核对同步权限"))
            }catch(_:Exception){
                consumeManual(intent)
                if(intent?.action=="stop"){
                    stopVersion.incrementAndGet()
                    pendingManual.set(null)
                    WdRealtimeChoice.clearImmediately(this)
                }
                state.value="系统未允许实时同步，请在应用前台重试"
                stopSelfResult(startId)
                return START_NOT_STICKY
            }
        }
        if(intent?.action=="stop"){
            stopVersion.incrementAndGet()
            pendingManual.set(null)
            job?.cancel()
            WdRealtimeChoice.clearImmediately(this)
            stopSelf()
            return START_NOT_STICKY
        }
        val tokenMatches=consumeManual(intent)
        if(job!=null)return START_NOT_STICKY
        val explicit=intent?.action==MANUAL
        if(intent?.action!=RESTORE && !tokenMatches){
            stopSelfResult(startId)
            return START_NOT_STICKY
        }
        state.value="正在核对同步权限"
        job=scope.launch {
            try {
                val gate=WdRealtimeChoice.gate(applicationContext)
                ensureActive()
                val requested=WdRealtimeChoice.requested(applicationContext)
                if(!WdRealtimePolicy.allowStart(explicit,tokenMatches,requested,gate.eligible==true)){
                    state.value=gate.reason
                    if(gate.eligible==false)WdRealtimeChoice.saveRequested(applicationContext,false,gate.reason)
                    else if(gate.eligible==null)WdRealtimeChoice.recordIssue(applicationContext,gate.reason)
                    return@launch
                }
                ensureActive()
                if(version!=stopVersion.get())return@launch
                if(explicit)WdRealtimeChoice.saveRequested(applicationContext,true)
                if(version!=stopVersion.get()){
                    WdRealtimeChoice.saveRequested(applicationContext,false)
                    return@launch
                }
                ensureActive()
                running=true
                val ticket=WdPower.ticket(applicationContext)
                onStatus("正在连接 Big")
            serial.lock()
            try {
                var delayMs=2000L
                while(isActive && WdRealtimeChoice.requested(this@WdMessagingService)){
                    val eligibility=WdRealtimeChoice.eligibility(this@WdMessagingService)
                    if(eligibility==false) {
                        WdRealtimeChoice.saveRequested(this@WdMessagingService,false,"同步授权已撤回或WD已关闭")
                        state.value=WdRealtimeChoice.issue(this@WdMessagingService)
                        break
                    }
                    if(eligibility==null) {
                        onStatus("无法读取配对状态，正在重试")
                        retryDelay(delayMs);delayMs=(delayMs*2).coerceAtMost(60000L)
                        continue
                    }
                    val generation=wake.generation()
                    try {
                        val app=applicationContext
                        if(WdPower.during(app,ticket){WdClient.sync(app,cap=4,realtime=true,continueWork={isActive && WdRealtimeChoice.requested(app)})})continue
                        if(!isActive)break
                        onStatus("正在同步消息")
                        WdPower.during(app,ticket){WdClient.awaitChange(app,generation)}
                        delayMs=2000L
                    }catch(e:Exception){
                        if(!isActive)break
                        if(e is WdClient.NotEnrolled || e is WdClient.ScopeDenied ||
                            (e is WdClient.TransportError && e.code in listOf(401,403,404))){
                            state.value=if(e is WdClient.TransportError && e.code==404)"Big 暂不支持实时同步" else "请检查配对与权限"
                            if(e is WdClient.TransportError && e.code==404) WdRealtimeChoice.recordIssue(this@WdMessagingService,state.value)
                            else WdRealtimeChoice.saveRequested(this@WdMessagingService,false,state.value)
                            break
                        }
                        if(e is WakeChanged || generation!=wake.generation() && e is java.io.IOException && e !is javax.net.ssl.SSLException)continue
                        onStatus("连接中断，正在重试")
                        retryDelay(delayMs)
                        delayMs=(delayMs*2).coerceAtMost(60000L)
                    }
                }
            }finally{serial.unlock()}
            }catch(e:CancellationException){throw e}
            catch(_:Exception){state.value="无法确认同步状态，请重试"}
            finally{if(isActive){running=false;stopSelf()}}
        }
        return START_NOT_STICKY
    }
    private suspend fun onStatus(label:String)=withContext(Dispatchers.Main){
        if(state.value!=label){state.value=label;getSystemService(NotificationManager::class.java).notify(ID,status(label))}
    }
    override fun onDestroy(){
        running=false
        scope.cancel()
        val conn=wake.clear()
        if(conn!=null)Thread{conn.disconnect()}.start()
        if(state.value in listOf("正在核对同步权限","正在同步消息","正在连接 Big","连接中断，正在重试"))state.value="未开启"
        stopForeground(STOP_FOREGROUND_REMOVE)
        // Preserve ordinary notification delivery after yielding to or stopping realtime.
        if(WdPower.enabled(applicationContext))runCatching { WdClient.schedule(applicationContext) }
        super.onDestroy()
    }
}



