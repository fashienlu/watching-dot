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
        check(t.at(1200)==date/1000)
        check(t.at(27000)-date/1000==26L)
        check(NoticePageTime.from(0,1000,1200)==null)
        check(NoticePageTime.from(date,1000,4001)==null)
        check(NoticePageTime.from(date,1000,999)==null)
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
