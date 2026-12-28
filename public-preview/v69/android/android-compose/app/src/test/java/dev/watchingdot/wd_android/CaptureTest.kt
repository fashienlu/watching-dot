package dev.watchingdot.wd_android
import android.app.Notification
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class CaptureTest {
 @Test fun nonSemantic(){
   val n=Notification()
   n.extras=android.os.Bundle()
   assertEquals("未知",NativeCapture.classify(n))
   n.extras.putString(Notification.EXTRA_TEXT,"call message 55%")
   assertEquals("普通",NativeCapture.classify(n))
   n.extras.putInt(Notification.EXTRA_PROGRESS_MAX,100)
   assertEquals("进度",NativeCapture.classify(n))
   n.category="msg";n.flags=Notification.FLAG_ONGOING_EVENT
   assertEquals("常驻 · 消息",NativeCapture.classify(n))
   n.category="call";n.flags=Notification.FLAG_FOREGROUND_SERVICE
   assertEquals("前台服务 · 通话",NativeCapture.classify(n))
 }
 @Test fun scoped(){
   assertNotEquals(NativeCapture.hash("ab","c"),NativeCapture.hash("a","bc"))
   assertNotEquals(NativeCapture.hash("device1","key"),NativeCapture.hash("device2","key"))
   assertEquals("posted",NativeCapture.state(null,false))
   assertEquals("updated",NativeCapture.state("posted",false))
   assertEquals("removed",NativeCapture.state("updated",true))
   assertEquals("posted",NativeCapture.state("removed",false))
 }
 @Test fun search(){
   val m=Message(1,true,"alpha",false,1700000000,true,"qa.app","title","消息","更新")
   for(q in listOf("alpha","qa.app","title","消息","更新"))assertTrue(m.matches(q,m.localDay(),"通知"))
 }
 @Test fun persistedReplayAndLifecycle(){
   val c=org.robolectric.RuntimeEnvironment.getApplication()
   val key=NativeCapture.hash("test-device","notification")
   fun enqueue(fp:String,removed:Boolean=false)=Queue(c){text,_->text}.use{q->
      q.capture(key,fp,removed){v,s->v.toString() to org.json.JSONObject().put("state",s)}
   }
   assertTrue(enqueue("one"));assertTrue(enqueue("one"));assertTrue(enqueue("two"))
   assertTrue(enqueue("gone",true));assertTrue(enqueue("duplicate removal",true))
   assertTrue(enqueue("one"))
   val page=Queue(c).use{it.page()}
   assertEquals(listOf("1","2","3","4"),page.map{it.first})
   assertEquals(listOf("posted","updated","removed","posted"),page.map{org.json.JSONObject(it.second).getString("state")})
 }
}