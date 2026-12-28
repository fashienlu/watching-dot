package dev.watchingdot.wd_android

import android.content.*
import java.util.concurrent.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLog

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class HistoryLockTest {
    @Test fun foregroundEntersDuringHistoryIteration() {
        val app=RuntimeEnvironment.getApplication()
        val base=app.getSharedPreferences("synthetic-only",0)
        val iterating=CountDownLatch(1)
        val release=CountDownLatch(1)
        val acquired=CountDownLatch(1)
        val p=object:SharedPreferences by base{
            override fun getAll():MutableMap<String,*> = object:LinkedHashMap<String,Any>(){
                override val keys:MutableSet<String> get(){
                    iterating.countDown()
                    check(release.await(6,TimeUnit.SECONDS))
                    return super.keys
                }
            }
        }
        val context=object:ContextWrapper(app){
            override fun getSharedPreferences(name:String,mode:Int):SharedPreferences=p
        }
        val pool=Executors.newFixedThreadPool(2)
        try {
            val history=pool.submit<Int>{WdClient.conversation(context).length()}
            check(iterating.await(3,TimeUnit.SECONDS))
            val fg=pool.submit<Boolean>{WdClient.sync(context,4,true){acquired.countDown();false}}
            val entered=acquired.await(1200,TimeUnit.MILLISECONDS)
            fun phases()=ShadowLog.getLogsForTag("WdSyncDiag").map{it.msg.substringBefore(" ")}
            println("during history: "+phases()+" entered="+entered)
            release.countDown()
            check(history.get(2,TimeUnit.SECONDS)==0)
            check(!fg.get(2,TimeUnit.SECONDS))
            println("after release: "+phases())
            check(entered){"foreground blocked behind history traversal"}
        }finally{release.countDown();pool.shutdownNow()}
    }
    @Test fun snapshotMerge() {
        val data=mapOf(
            "inbox-page:1" to """[{"seq":3},{"seq":1,"kind":"notification","source":"S"}]""",
            "sent-history" to """[{"seq":2},{"seq":3,"body":"old"}]""",
            "history" to """{"events":[{"seq":3,"body":"new"}]}""",
            "capture:S:1" to """{"app":"A","capture":{"appVersion":5}}""",
            "source-icon:S:A:5" to "synthetic")
        val rows=WdClient.mergeConversation(data){value,purpose->
            check(data[if(purpose=="sent-history:v1")"sent-history" else purpose]==value)
            value
        }
        check((0 until rows.length()).map{rows.getJSONObject(it).getInt("seq")}==listOf(1,2,3))
        check(rows.getJSONObject(2).getString("body")=="new")
        check(rows.getJSONObject(0).getJSONObject("capture").getString("rgba32")=="synthetic")
    }
}