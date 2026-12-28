package dev.watchingdot.wd_android

import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.json.JSONObject

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class NoticeTest {
    @Test fun pageTimeIsIndependentOfDeviceWallClock() {
        val date=1797943829000L
        val t=checkNotNull(NoticePageTime.from(date,1000,1200))
        check(t.at(1200)==date/1000+1L && t.lowerAt(1200)==date/1000)
        check(t.at(27000)-date/1000==26L && t.lowerAt(27000)-date/1000==25L)
        check(NoticePageTime.from(0,1000,1200)==null)
        check(NoticePageTime.from(date,1000,4001)==null)
        check(NoticePageTime.from(date,1000,999)==null)
        check(runCatching{t.at(31201)}.isFailure)
        check(runCatching{t.lowerAt(1199)}.isFailure)
        check(NoticePageTime.from(Long.MAX_VALUE,1000,1200)==null)
    }
    private val c get()=org.robolectric.RuntimeEnvironment.getApplication()
    private val id="a".repeat(32)
    private fun parse(kind:String, rev:Int=1, op:String="begin", sid:String=id, age:Long=0, source:String="big"):NoticeCommand {
        val templates=WdNotices.templates(c)
        val spec=templates.single { it.kind==kind }
        val now=System.currentTimeMillis()/1000
        val body=JSONObject().put("sid",sid).put("rev",rev).put("kind",kind).put("op",op)
            .put("title",spec.title).put("body",spec.body).put("silent",false).put("issued",now-age)
        val e=JSONObject().put("source",source).put("target","phone").put("kind","text")
            .put("id","wdnotice.$sid.$rev").put("at",now).put("body","WDN1 "+body)
        return NoticeCommand.parse(e,"phone",now,templates)
    }
    @Test fun authenticatedOffsetAndFutureBounds(){
        val templates=WdNotices.templates(c)
        val spec=templates.single{it.kind=="short"}
        fun event(at:Long,issued:Long,source:String="big"):JSONObject {
            val body=JSONObject().put("sid",id).put("rev",1).put("kind","short").put("op","begin")
                .put("title",spec.title).put("body",spec.body).put("silent",true).put("issued",issued)
            return JSONObject().put("source",source).put("target","phone").put("kind","text")
                .put("id","wdnotice.$id.1").put("at",at).put("body","WDN1 "+body)
        }
        val local=System.currentTimeMillis()/1000
        for(offset in listOf(-20L,20L)){
            val remote=local+offset
            val time=checkNotNull(NoticePageTime.from(remote*1000,1000,3800))
            val (expiry,future)=time.boundsAt(3800)
            check(expiry==remote+3 && future==remote)
            check(NoticeCommand.parse(event(remote,remote),"phone",expiry,templates,futureNow=future).issued==remote)
            check(runCatching{NoticeCommand.parse(event(remote+4,remote+4),"phone",expiry,templates,futureNow=future)}.isFailure)
            check(runCatching{NoticeCommand.parse(event(remote-23,remote-23),"phone",expiry,templates,futureNow=future)}.isFailure)
            check(runCatching{NoticeCommand.parse(event(remote,remote,"untrusted"),"phone",expiry,templates,futureNow=future)}.isFailure)
        }
        check(NoticePageTime.from(0,1000,1001)==null)
    }
    @Test fun expiredFinishDoesNotCancelAndReplayUsesTrustedClock(){
        val sid=java.util.UUID.randomUUID().toString().replace("-","")
        val now=System.currentTimeMillis()/1000+20
        val begin=parse("qa",sid=sid).copy(issued=now)
        check(WdNotices.apply(c,begin,"clock-phone",{now})=="ongoing-denied")
        val old=parse("qa",2,"cancel",sid=sid).copy(issued=now-26)
        check(WdNotices.apply(c,old,"clock-phone",{now})=="expired")
        check(c.getSystemService(android.app.NotificationManager::class.java).activeNotifications.isNotEmpty())
        check(runCatching{WdNotices.apply(c,begin,"clock-phone",{now+1})}.isFailure)
        val fresh=old.copy(issued=now)
        check(WdNotices.apply(c,fresh,"clock-phone",{now})=="removed")
    }
    @Test fun temporaryPermissionReadFailureIsNotRevocation(){
        val pkg=WdNotificationOwner.REACT
        val active="$pkg/dev.watchingdot.wd_android.WdNotificationListener"
        check(WdNotificationAccess.ownerEligibility(pkg,true,active,true)==true)
        check(WdNotificationAccess.ownerEligibility(pkg,true,null,true)==null)
        check(WdNotificationAccess.ownerEligibility(pkg,null,active,true)==null)
        check(WdNotificationAccess.ownerEligibility(pkg,false,active,true)==false)
        check(WdNotificationAccess.ownerEligibility(pkg,true,active,false)==false)
        check(WdNotificationAccess.ownerEligibility(pkg,true,"other/app",true)==false)
    }
    @Test fun realtimeSettingsGateIsIndependentOfChatHistory(){
        val stale=Snapshot()
        check(!stale.powered && !stale.post)
        check(WdRealtimeChoice.canStart(WdRealtimeChoice.Gate.READY))
        for(gate in WdRealtimeChoice.Gate.entries.filter{it!=WdRealtimeChoice.Gate.READY}){
            check(!WdRealtimeChoice.canStart(gate))
            check(gate.reason.isNotBlank())
        }
        check(WdRealtimeChoice.Gate.UNKNOWN.eligible==null)
        check(WdRealtimeChoice.Gate.NOTIFICATIONS.eligible==false)
        check(WdRealtimeChoice.Gate.CHANNEL_BLOCKED.eligible==false)
    }
    @Test fun amoledPaletteIsBlackAndNeutral(){
        val b=androidx.compose.ui.graphics.Color.Black
        val panels=listOf(night.background,night.surface,night.surfaceVariant,night.surfaceContainer,
            night.surfaceContainerLowest,night.surfaceContainerLow,night.surfaceContainerHigh,night.surfaceContainerHighest,
            night.surfaceBright,night.surfaceDim)
        check(night.background==b && night.surface==b && night.surfaceContainerLowest==b && night.surfaceDim==b)
        check(panels.all{it.alpha==1f && it.red==it.green && it.green==it.blue})
        check(night.surfaceContainerLow==androidx.compose.ui.graphics.Color(0xFF111111))
        check(night.surfaceContainer==androidx.compose.ui.graphics.Color(0xFF1A1A1A))
        check(night.surfaceContainerHigh==androidx.compose.ui.graphics.Color(0xFF252525))
        check(night.outline==androidx.compose.ui.graphics.Color(0xFF777777))
        check(night.primary.red==night.primary.green && night.primary.green==night.primary.blue)
        check(night.onSurface.red>0.9f)
    }
    @Test fun lossAndWrongReceiptDoNotCommit(){
        val prefs=c.getSharedPreferences("retry",0)
        val calls=mutableListOf<String>()
        var publishes=0
        fun attempt(reply:()->JSONObject){
            AckJournal(prefs,{s,_->s},{s,_->s}).deliver("phone",17,"wdack.test",{calls.add(it);reply()}){
                publishes++
                "WDA1 first"
            }
        }
        check(runCatching{attempt{error("offline")}}.isFailure)
        val r=JSONObject().put("id","wdack.test").put("kind","text").put("target","big").put("source","wrong").put("seq",19)
        check(runCatching{attempt{r}}.isFailure)
        check(!prefs.contains("wd-confirmed-phone"))
        attempt{r.put("source","phone")}
        attempt{error("duplicate")}
        check(calls==List(3){"WDA1 first"} && publishes==1 && prefs.getLong("wd-confirmed-phone",0)==17L)
    }
    @Test fun oldServerKeepsOriginalAndStableId(){
        val body=JSONObject().put("kind","notification").put("id","stable").put("title","title").put("body","text").put("publishedAt",123L)
        val req=JSONObject().put("body",body)
        val legacy=checkNotNull(NoticePayload.legacy(req))
        check(body.has("publishedAt") && legacy.getJSONObject("body").getString("body")=="title\ntext")
        check(legacy.getJSONObject("body").getString("id")=="stable" && NoticePayload.legacy(legacy)==null)
    }
    @Test fun utf8Bound(){
        val text="测试📎".repeat(3000)
        val result=NoticePayload.bounded(text)
        check(result.toByteArray().size in 16381..16384 && !result.last().isHighSurrogate() && text.startsWith(result))
    }
    @Test fun invalid() {
        check(runCatching { parse("qa",age=50) }.isFailure)
        check(runCatching { parse("qa",source="third") }.isFailure)
        check(runCatching { parse("progress") }.isFailure)
        check(runCatching { parse("picture") }.isFailure)
        check(runCatching { parse("open",2,"update") }.isFailure)
        check(runCatching { WdNotices.apply(c,parse("live"),"phone") }.isFailure)
    }
    @Test fun lifecycle() {
        val nm=c.getSystemService(android.app.NotificationManager::class.java)
        check(WdNotices.apply(c,parse("qa"),"phone")=="ongoing-denied")
        check(WdNotices.apply(c,parse("qa",2,"update"),"phone")=="ongoing-denied")
        check(nm.activeNotifications.size==1)
        check(runCatching { WdNotices.apply(c,parse("qa",2,"update"),"phone") }.isFailure)
        check(WdNotices.apply(c,parse("qa",3,"cancel"),"phone")=="removed")
        check(nm.activeNotifications.isEmpty())
        check(runCatching { WdNotices.apply(c,parse("qa",4,"update"),"phone") }.isFailure)
    }
    @Test fun expiryAndStyles() {
        val nm=c.getSystemService(android.app.NotificationManager::class.java)
        for(kind in listOf("short","long","chat","result","alert","open")){
            check(WdNotices.apply(c,parse(kind,sid=java.util.UUID.randomUUID().toString().replace("-","")),"phone")=="posted")
        }
        check(nm.activeNotifications.size==6)
        check(nm.activeNotifications.single { it.notification.actions?.size==1 }.notification.actions[0].title=="打开 WD")
        val progress=parse("busy")
        check(WdNotices.apply(c,progress,"phone")=="posted")
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idleFor(46,java.util.concurrent.TimeUnit.SECONDS)
        check(nm.activeNotifications.none { it.tag?.startsWith("wd.activity.")==true })
    }
    @Test fun pullWindowIsBoundToApprovalAndLease(){
        WdNotices.reset(c)
        val first=WdNotices.authorize("phone","验收")
        check(WdNotices.needsPull("phone",first))
        check(!WdNotices.needsPull("other",first))
        val sid=WdNotices.authorize("phone","验收")
        check(!WdNotices.needsPull("phone",first))
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idleFor(61,java.util.concurrent.TimeUnit.SECONDS)
        check(!WdNotices.needsPull("phone",sid))
    }
    @Test fun disconnectStopsPullAndCannotReuseApproval(){
        WdNotices.reset(c)
        val sid=WdNotices.authorize("phone","授权会话")
        WdNotices.stopPull("other",sid)
        check(WdNotices.needsPull("phone",sid))
        WdNotices.stopPull("phone",sid)
        check(!WdNotices.needsPull("phone",sid))
        check(runCatching{WdNotices.apply(c,parse("live",sid=sid),"phone")}.isFailure)
        val active=WdNotices.authorize("phone","授权会话")
        WdNotices.apply(c,parse("live",sid=active),"phone")
        WdNotices.stopPull("phone",active)
        check(!WdNotices.needsPull("phone",active))
        check(c.getSystemService(android.app.NotificationManager::class.java).activeNotifications.isNotEmpty())
        WdNotices.reset(c)
    }
    @Test fun restart() {
        val sid=WdNotices.authorize("phone","授权会话")
        WdNotices.apply(c,parse("live",sid=sid),"phone")
        check(WdNotices.needsPull("phone",sid))
        WdNotices.reset(c)
        check(!WdNotices.needsPull("phone",sid))
        check(c.getSystemService(android.app.NotificationManager::class.java).activeNotifications.isEmpty())
        check(runCatching { WdNotices.apply(c,parse("live",sid=sid),"phone") }.isFailure)
    }
}

