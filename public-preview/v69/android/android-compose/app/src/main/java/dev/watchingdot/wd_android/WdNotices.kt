package dev.watchingdot.wd_android

import android.app.*
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.os.*
import android.provider.Settings
import com.watchingdotmobile.MainActivity
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

class WdApp : Application() {
    // Set only by a trusted in-process pairing bootstrap. No persistent or automatic opt-in.
    internal var directProvider by androidx.compose.runtime.mutableStateOf<EnrolledProvider?>(null)
        private set
    @Synchronized internal fun installDirect(provider:EnrolledProvider?) {
        directProvider?.forget()
        directProvider=provider
    }
    override fun onCreate() {
        super.onCreate()
        WdNotices.reset(this)
    }
}

internal data class NoticeSpec(val kind:String, val title:String, val body:String, val ongoing:Boolean)
internal data class NoticeCommand(val sid:String,val rev:Int,val op:String,val spec:NoticeSpec,
    val silent:Boolean,val progress:Int,val picture:String,val issued:Long) {
    val live get() = spec.kind in setOf("live","qa")
    val finish get() = op in setOf("end","cancel","fail")
    val token get() = "$sid.$rev"
    companion object {
        fun parse(e:JSONObject, device:String, now:Long, templates:List<NoticeSpec>,allowExpired:Boolean=false,futureNow:Long=now):NoticeCommand {
            require(e.getString("source")=="big" && e.getString("target")==device && e.getString("kind")=="text")
            val raw=e.getString("body")
            require(raw.startsWith("WDN1 ") && raw.length<=6500)
            val j=JSONObject(raw.substring(5))
            val sid=j.getString("sid")
            val rev=j.getInt("rev")
            require(sid.matches(Regex("[0-9a-f]{32}")) && rev in 1..10000 && e.getString("id")=="wdnotice.$sid.$rev")
            val issued=j.getLong("issued")
            require(futureNow<=now && issued in 1..futureNow+3 && e.getLong("at") in 1..futureNow+3 && (allowExpired || (issued>=now-25 && e.getLong("at")>=now-25)))
            val template=templates.single { it.kind==j.getString("kind") }
            val op=j.getString("op")
            require(if (rev==1) op=="begin" else template.ongoing && op in setOf("update","end","cancel","fail"))
            val title=j.getString("title")
            val body=j.getString("body")
            require(title.isNotBlank() && title.length<=80 && body.isNotBlank() && body.length<=if(template.kind=="long")4000 else 320)
            require(!title.any { it.isISOControl() } && !body.contains(0.toChar()))
            val progress=j.optInt("progress",-1)
            require(if(template.kind=="progress") progress in 0..100 else progress == -1)
            val picture=j.optString("picture","")
            require(if(template.kind=="picture")picture.matches(Regex("[a-f0-9]{64}")) else picture.isEmpty())
            if(template.kind in setOf("live","qa","chat"))require(title==template.title)
            if(template.kind=="qa")require(body==template.body)
            return NoticeCommand(sid,rev,op,template.copy(title=title,body=body),j.getBoolean("silent"),progress,picture,issued)
        }
    }
}

internal object WdNotices {
    const val INBOX="wd.big.inbox"
    const val TASK="wd.task"
    const val LIVE="wd.activity"
    const val QUIET="wd.quiet"
    const val RESULT="wd.result"
    private const val TAG="wd.activity."
    private const val LEASE=45000L
    private val handler by lazy { Handler(Looper.getMainLooper()) }
    private data class Active(val command:NoticeCommand,val start:Long,val deadline:Long,val device:String)
    private val sessions=mutableMapOf<String,Active>()
    private var approval:String?=null
    private var approvalUntil=0L
    private var approvedDevice=""
    private var approvedTask=""
    private fun manager(c:Context)=c.getSystemService(NotificationManager::class.java)
    fun templates(c:Context):List<NoticeSpec> {
        val a=JSONArray(c.assets.open("wd-notices.json").bufferedReader().use { it.readText() })
        return (0 until a.length()).map { i -> a.getJSONObject(i).let {
            NoticeSpec(it.getString("kind"),it.getString("title"),it.getString("body"),it.getBoolean("ongoing"))
        } }
    }
    @Synchronized fun authorize(device:String,task:String):String {
        require(task.isNotBlank() && task.length<=320)
        require(device.isNotBlank())
        check(sessions.values.none { it.command.spec.kind=="live" })
        approvedTask=task
        approvedDevice=device
        approvalUntil=SystemClock.elapsedRealtime()+60000
        return UUID.randomUUID().toString().replace("-","").also { approval=it }
    }
    private var disconnectedSid:String?=null
    @Synchronized fun stopPull(device:String,sid:String) {
        if(approval==sid && approvedDevice==device){approval=null;approvedTask=""}
        // Keep a published indicator until its original lease expires. Losing
        // transport is not evidence that an active operation has ended.
        if(sessions[sid]?.device==device)disconnectedSid=sid
    }
    @Synchronized fun needsPull(device:String,sid:String):Boolean {
        if(disconnectedSid==sid)return false
        val now=SystemClock.elapsedRealtime()
        if(approval==sid && approvedDevice==device && now<approvalUntil)return true
        val live=sessions[sid]?:return false
        return live.device==device && live.command.spec.kind=="live" && live.deadline>now
    }
    @Synchronized fun reset(c:Context) {
        approval=null
        sessions.clear()
        runCatching { manager(c).activeNotifications.filter { it.tag?.startsWith(TAG)==true }.forEach { manager(c).cancel(it.tag,it.id) } }
    }
    val channels=mapOf(INBOX to "Big 消息", TASK to "后台任务", LIVE to "实时活动", RESULT to "完成与提醒", QUIET to "静音通知")
    fun channels(c:Context) {
        if(Build.VERSION.SDK_INT>=26) channels.forEach { (id,name) ->
            manager(c).createNotificationChannel(NotificationChannel(id,name,if(id==QUIET||id==TASK) NotificationManager.IMPORTANCE_LOW else NotificationManager.IMPORTANCE_DEFAULT))
        }
    }
    fun settings(c:Context,id:String):Boolean=runCatching {
        channels(c)
        val action=if(id=="promotion" && Build.VERSION.SDK_INT>=36) Settings.ACTION_APP_NOTIFICATION_PROMOTION_SETTINGS else Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS
        c.startActivity(Intent(action).putExtra(Settings.EXTRA_APP_PACKAGE,c.packageName).putExtra(Settings.EXTRA_CHANNEL_ID,id))
        true
    }.getOrDefault(false)
    fun allowed(c:Context)=Build.VERSION.SDK_INT>=36 && runCatching { manager(c).canPostPromotedNotifications() }.getOrDefault(false)
    @Suppress("DEPRECATION")
    private fun builder(c:Context,channel:String):Notification.Builder {
        val open=PendingIntent.getActivity(c,0,Intent(c,MainActivity::class.java),PendingIntent.FLAG_IMMUTABLE)
        return (if(Build.VERSION.SDK_INT>=26) Notification.Builder(c,channel) else Notification.Builder(c))
            .setSmallIcon(android.R.drawable.stat_notify_chat).setContentIntent(open)
            .setVisibility(Notification.VISIBILITY_PRIVATE).setOnlyAlertOnce(true)
    }
    fun inbox(c:Context,seq:Long,line:String) {
        channels(c)
        manager(c).notify("wd.big.inbox.$seq",1,builder(c,INBOX).setContentTitle("Watching Dot · Big")
            .setContentText(line).setAutoCancel(true).build())
    }
    private fun image(c:Context,id:String):android.graphics.Bitmap {
        val row=WdClient.findAttachmentById(c,id).getJSONObject("attachment")
        require(row.getLong("size") in 1..8388608L)
        val bytes=WdClient.download(c,id,row.getLong("size"),row.getString("sha256"))
        val opts=BitmapFactory.Options().apply { inJustDecodeBounds=true }
        BitmapFactory.decodeByteArray(bytes,0,bytes.size,opts)
        require(opts.outWidth in 1..8192 && opts.outHeight in 1..8192 && opts.outMimeType in setOf("image/png","image/jpeg","image/webp"))
        opts.inJustDecodeBounds=false
        while(maxOf(opts.outWidth,opts.outHeight)/opts.inSampleSize.coerceAtLeast(1)>768)opts.inSampleSize=opts.inSampleSize.coerceAtLeast(1)*2
        return checkNotNull(BitmapFactory.decodeByteArray(bytes,0,bytes.size,opts))
    }
    suspend fun localTest(c:Context, report:(String)->Unit) {
        val sid=UUID.randomUUID().toString().replace("-","")
        val template=templates(c).single { it.kind=="qa" }
        suspend fun deliver(rev:Int,op:String)=kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
            apply(c,NoticeCommand(sid,rev,op,template,false,-1,"",System.currentTimeMillis()/1000),"local-test")
        }
        try {
            for(i in 1..2){
                val status=deliver(i,if(i==1)"begin" else "update")
                val result=when(status){
                    "promoted"->"系统已提升"
                    "ongoing","ongoing-denied","ongoing-ineligible"->"已常驻，未提升"
                    else->{report("未确认发布 · "+status);return}
                }
                report((if(i==1)"测试开始" else "同一通知已更新")+" · "+result)
                kotlinx.coroutines.delay(4000)
            }
            val end=deliver(3,"cancel")
            report(if(end=="removed")"测试已结束，已核对撤销" else "撤销未确认")
        } catch(e:kotlinx.coroutines.CancellationException){throw e}
        catch(_:Exception){report("未确认发布，请检查通知权限或通道")}
        finally { synchronized(this){cancel(c,sid)} }
    }

    private fun posted(c:Context,tag:String,token:String):Notification? {
        repeat(10) {
            manager(c).activeNotifications.firstOrNull { it.tag==tag && it.id==7 && it.notification.extras.getString("wd.token")==token }?.let { return it.notification }
            Thread.sleep(60)
        }
        return null
    }
    @Synchronized fun expire(c:Context,sid:String,revision:Int){
        val current=sessions[sid]?:return
        if(current.command.rev==revision && SystemClock.elapsedRealtime()>=current.deadline)cancel(c,sid)
    }
    private fun cancel(c:Context,sid:String) {
        sessions.remove(sid)
        manager(c).cancel(TAG+sid,7)
    }
    @Synchronized fun apply(c:Context,cmd:NoticeCommand,device:String,seconds:()->Long={System.currentTimeMillis()/1000}):String {
        val now=SystemClock.elapsedRealtime()
        val old=sessions[cmd.sid]
        val spec=cmd.spec
        val tag=(if(spec.ongoing)TAG else "wd.once.")+cmd.sid
        require(WdPower.enabled(c))
        // Ignore replays of a completed or active command even if a server assigns another seq.
        val seen=c.getSharedPreferences("wd-notice-replay",Context.MODE_PRIVATE)
        val epoch=seconds()
        // Reject an expired command before recording replay state or processing a finish.
        if(epoch-cmd.issued !in -3L..25L)return "expired"
        val key=device+"."+cmd.token
        require(!seen.contains(key))
        val edit=seen.edit()
        seen.all.forEach { (k,v) -> if(k.startsWith("$device.") && v is Long && v < epoch-90)edit.remove(k) }
        check(edit.putLong(key,epoch).commit())
        if(cmd.rev==1){
            require(old==null && sessions.size<8)
            if(spec.kind=="live"){
                require(approval==cmd.sid && now<approvalUntil && approvedDevice==device && approvedTask==spec.body)
                approvedTask=""
                approval=null
            }
        } else {
            require(old!=null && old.command.rev+1==cmd.rev && old.command.spec.kind==spec.kind && old.device==device)
            require(old.deadline>now && old.command.silent==cmd.silent)
            if(cmd.live)require(old.command.spec.body==spec.body)
            if(!cmd.finish)require(manager(c).activeNotifications.any { it.tag==tag && it.id==7 && it.notification.extras.getString("wd.token")==old.command.token })
        }
        val nm=manager(c)
        if(cmd.finish){
            cancel(c,cmd.sid)
            repeat(10) {
                if(nm.activeNotifications.none { it.tag==tag && it.id==7 }){
                    if(cmd.op!="cancel" && nm.areNotificationsEnabled())runCatching {
                        val result=if(cmd.op=="fail")"任务失败" else "任务结束"
                        nm.notify("wd.result."+cmd.sid,8,builder(c,if(cmd.silent)QUIET else RESULT)
                            .setContentTitle(result).setContentText(if(spec.kind=="live")"主屏使用提示已结束" else spec.title).setAutoCancel(true).build())
                    }
                    return "removed"
                }
                Thread.sleep(60)
            }
            return "unconfirmed"
        }
        channels(c)
        val channel=when {cmd.silent->QUIET;cmd.live->LIVE;spec.ongoing->TASK;spec.kind in setOf("result","alert")->RESULT;else->INBOX}
        if(!nm.areNotificationsEnabled() || (Build.VERSION.SDK_INT>=26 && nm.getNotificationChannel(channel)?.importance==0))return "blocked"
        val start=old?.start?:System.currentTimeMillis()
        val b=builder(c,channel).setContentTitle(spec.title).setContentText(spec.body).setWhen(start).setShowWhen(true)
            .setOngoing(spec.ongoing).setAutoCancel(!spec.ongoing).setSubText("Big · Watching Dot")
        val extras=Bundle().apply { putString("wd.token",cmd.token) }
        if(cmd.live){
            b.setUsesChronometer(true)
            if(allowed(c))extras.putBoolean("android.requestPromotedOngoing",true)
        }
        b.addExtras(extras)
        if(spec.ongoing && Build.VERSION.SDK_INT>=26)b.setTimeoutAfter(LEASE)
        if(cmd.silent && Build.VERSION.SDK_INT<26)b.setSound(null).setVibrate(null)
        when(spec.kind){
            "long"->b.setStyle(Notification.BigTextStyle().bigText(spec.body))
            "picture"->b.setStyle(Notification.BigPictureStyle().bigPicture(image(c,cmd.picture)))
            "chat"->b.setStyle(Notification.MessagingStyle("我").addMessage(spec.body,start,"Big"))
            "progress","busy"->b.setProgress(100,maxOf(0,cmd.progress),spec.kind=="busy")
            "open"->b.addAction(android.R.drawable.ic_menu_view,"打开 WD",PendingIntent.getActivity(c,1,Intent(c,MainActivity::class.java),PendingIntent.FLAG_IMMUTABLE))
        }
        val n=b.build()
        val eligible=cmd.live && Build.VERSION.SDK_INT>=36 && n.hasPromotableCharacteristics()
        WdPower.requireOn(c)
        if(seconds()-cmd.issued !in -3L..25L)return "expired"
        nm.notify(tag,7,n)
        val actual=posted(c,tag,cmd.token)
        if(actual==null || (spec.ongoing && actual.flags and Notification.FLAG_ONGOING_EVENT==0)){
            if(spec.ongoing)cancel(c,cmd.sid)
            return "unconfirmed"
        }
        if(spec.ongoing){
            val entry=Active(cmd,start,now+LEASE,device)
            sessions[cmd.sid]=entry
            handler.postDelayed({ synchronized(this){if(sessions[cmd.sid]===entry)cancel(c,cmd.sid)} },LEASE)
            if(Build.VERSION.SDK_INT<26){
                val intent=Intent(c,WdExpiry::class.java).setAction(cmd.sid).putExtra("revision",cmd.rev)
                val pending=PendingIntent.getBroadcast(c,0,intent,PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
                c.getSystemService(AlarmManager::class.java).setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP,entry.deadline,pending)
            }
        }
        return when {
            !cmd.live->"posted"
            Build.VERSION.SDK_INT>=36 && actual.flags and Notification.FLAG_PROMOTED_ONGOING!=0->"promoted"
            !allowed(c)->"ongoing-denied"
            !eligible->"ongoing-ineligible"
            else->"ongoing"
        }
    }
}



class WdExpiry:android.content.BroadcastReceiver(){
    override fun onReceive(context:Context,intent:Intent){
        WdNotices.expire(context,intent.action?:return,intent.getIntExtra("revision",-1))
    }
}

// Use one authenticated HTTPS page only. Charge the request against the freshness budget.
internal class NoticePageTime private constructor(private val date:Long, private val start:Long,private val received:Long) {
    // HTTP Date has one-second precision. Bound uncertainty to the measured request,
    // never use a phone wall clock or reuse a time anchor on another authenticated page.
    fun now():Long=at(SystemClock.elapsedRealtime())
    fun bounds():Pair<Long,Long> = boundsAt(SystemClock.elapsedRealtime())
    private fun valid(t:Long) { require(t>=received && t-received<=30000L) }
    // Conservative latest server seconds for expiry; earliest for future timestamp checks.
    internal fun at(t:Long):Long { valid(t);return (date+999L+(t-start))/1000 }
    internal fun lowerAt(t:Long):Long { valid(t);return (date+(t-received))/1000 }
    internal fun boundsAt(t:Long):Pair<Long,Long> = at(t) to lowerAt(t)
    companion object {
        fun from(date:Long,start:Long,received:Long):NoticePageTime? {
            if(date<=0L || date>Long.MAX_VALUE-60000L || start<0L || received<start || received-start>3000L)return null
            return NoticePageTime(date,start,received)
        }
    }
}
