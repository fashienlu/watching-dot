package dev.watchingdot.wd_android

import kotlinx.coroutines.CancellationException
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.util.Base64
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class HistoryCostTest {
    private val key=SecretKeySpec(ByteArray(32){(it+17).toByte()},"AES") // synthetic JVM-only fixture, never app key
    private val random=SecureRandom()
    private fun seal(raw:String,purpose:String):String {
        val nonce=ByteArray(12).also{random.nextBytes(it)}
        val c=Cipher.getInstance("AES/GCM/NoPadding");c.init(Cipher.ENCRYPT_MODE,key,GCMParameterSpec(128,nonce));c.updateAAD(purpose.toByteArray());return Base64.getEncoder().encodeToString(nonce+c.doFinal(raw.toByteArray()))
    }
    private fun open(cipher:String,purpose:String):String{
        val bytes=Base64.getDecoder().decode(cipher);val c=Cipher.getInstance("AES/GCM/NoPadding");c.init(Cipher.DECRYPT_MODE,key,GCMParameterSpec(128,bytes.copyOfRange(0,12)));c.updateAAD(purpose.toByteArray());return c.doFinal(bytes.copyOfRange(12,bytes.size)).toString(Charsets.UTF_8)
    }
    @Test fun encrypted26001RecentReuseAndFullProgressWithoutMissingRows(){
        val data=linkedMapOf<String,String>()
        for(page in 0 until 130){
            val first=page*200+1;val rows=JSONArray()
            for(seq in first until first+200){
                rows.put(JSONObject().put("seq",seq).put("kind","notification").put("source","S").put("app","A"))
                val p="capture:S:$seq"
                data[p]=seal("""{"capture":{"appVersion":1},"title":"synthetic-$seq"}""",p)
            }
            val p="inbox-page:$first";data[p]=seal(rows.toString(),p)
        }
        data["source-icon:S:A:1"]=seal("synthetic-icon","source-icon:S:A:1")
        data["history"]=seal("""{"events":[{"seq":26001,"kind":"attachment","source":"big","attachment":{"name":"synthetic-file"}}]}""","history")
        val count=AtomicInteger();val cache=HistoryReadCache()
        // Simulate a finite per-call keystore cost, independently of JVM AES.
        val slow:(String,String)->String={v,p->count.incrementAndGet();Thread.sleep(2);open(v,p)}
        val baselineStart=System.nanoTime();val baseline=HistoryReader.read(data,slow,200);val baselineMs=(System.nanoTime()-baselineStart)/1_000_000;val baselineCalls=count.get()
        assertEquals(200,baseline.rows.length());assertTrue(baselineCalls>=200);count.set(0)
        val warm=HistoryReader.read(data,cache.reader(true,slow),200);assertEquals(baseline.rows.toString(),warm.rows.toString());assertEquals(baselineCalls,count.get());count.set(0)
        val repeatStart=System.nanoTime();val repeat=HistoryReader.read(data,cache.reader(true,slow),200);val repeatMs=(System.nanoTime()-repeatStart)/1_000_000
        assertEquals(0,count.get());assertEquals(baseline.rows.toString(),repeat.rows.toString())
        val fullCalls=AtomicInteger();val progress=mutableListOf<Pair<Int,Int>>();val start=System.nanoTime()
        val full=HistoryReader.read(data,cache.reader(false){c,a->fullCalls.incrementAndGet();open(c,a)},progress={n,total->progress.add(n to total)})
        val fullMs=(System.nanoTime()-start)/1_000_000
        assertEquals(26001,full.rows.length());assertEquals(0,full.errors);assertEquals(0 to 26001,progress.first());assertEquals(26001 to 26001,progress.last());assertTrue(progress.zipWithNext().all{it.first.first<=it.second.first});assertTrue(progress.all{it.second==26001})
        for(i in 0 until full.rows.length())assertEquals((i+1).toLong(),full.rows.getJSONObject(i).getLong("seq"))
        assertEquals("synthetic-1",full.rows.getJSONObject(0).getString("title"));assertEquals("synthetic-26000",full.rows.getJSONObject(25999).getString("title"));assertEquals("synthetic-file",full.rows.getJSONObject(26000).getJSONObject("attachment").getString("name"))
        assertTrue(fullCalls.get() in 25_000..26_000);assertTrue(cache.size()<=768);assertTrue(cache.retainedChars()<=2_000_000)
        println("actual synthetic JVM AES/GCM 26001 rows: cold recent=${baselineMs}ms opens=$baselineCalls simulated2ms/open, unchanged recent=${repeatMs}ms opens=${count.get()}, full=${fullMs}ms opens=${fullCalls.get()}, progress=${progress.size}; device hardware timing not claimed")
    }
    @Test fun exactCipherAndAadInvalidateWithoutKeepingFailedOrOldFullValues(){
        val cache=HistoryReadCache(2,300);val a=seal("original","capture:a");val b=seal("new","capture:a");val other=seal("other","capture:b")
        var calls=0;val decrypt:(String,String)->String={v,p->calls++;open(v,p)}
        assertEquals("original",cache.open(a,"capture:a",true,decrypt));assertEquals("original",cache.open(a,"capture:a",true,decrypt));assertEquals(1,calls)
        assertEquals("new",cache.open(b,"capture:a",true,decrypt));assertEquals(2,calls)
        assertThrows(Exception::class.java){cache.open(b,"capture:wrong",true,decrypt)};assertEquals(1,cache.size())
        assertEquals("other",cache.open(other,"capture:b",false,decrypt));assertEquals(1,cache.size());assertEquals("new",cache.open(b,"capture:a",true,decrypt))
        val c=seal("third","capture:c");val e=seal("fourth","capture:d");cache.open(c,"capture:c",true,decrypt);cache.open(e,"capture:d",true,decrypt);assertEquals(2,cache.size());assertTrue(cache.retainedChars()<=300)
        cache.clear();assertEquals(0,cache.size());assertEquals(0,cache.retainedChars());cache.open(b,"capture:a",true,decrypt);assertEquals(1,cache.size())
    }
    @Test fun cacheClearCannotReinsertInFlightPlaintext(){
        val cache=HistoryReadCache();val entered=CountDownLatch(1);val release=CountDownLatch(1);val worker=Executors.newSingleThreadExecutor()
        try{val f=worker.submit<String>{cache.open("cipher","capture:example",true){_,_->entered.countDown();check(release.await(2,TimeUnit.SECONDS));"synthetic"}};assertTrue(entered.await(2,TimeUnit.SECONDS));cache.clear();release.countDown();assertEquals("synthetic",f.get(2,TimeUnit.SECONDS));assertEquals(0,cache.size())}finally{release.countDown();worker.shutdownNow()}
    }
    @Test fun pickerGateContinuesSameWorkAndCancellationWhilePausedReleasesWorker(){
        val gate=HistoryReadGate();val active=AtomicBoolean(true);val count=AtomicInteger();val reached=CountDownLatch(1);val resume=CountDownLatch(1);val worker=Executors.newSingleThreadExecutor()
        try{gate.pause();val work=worker.submit<Int>{for(i in 0 until 3){reached.countDown();gate.checkpoint{if(!active.get())throw CancellationException()};count.incrementAndGet()};count.get()};assertTrue(reached.await(1,TimeUnit.SECONDS));Thread.sleep(180);assertEquals(0,count.get());gate.resume();assertEquals(3,work.get(2,TimeUnit.SECONDS));gate.pause();val cancelled=worker.submit<Boolean>{resume.countDown();try{gate.checkpoint{if(!active.get())throw CancellationException()};false}catch(_:CancellationException){true}};assertTrue(resume.await(1,TimeUnit.SECONDS));active.set(false);assertTrue(cancelled.get(2,TimeUnit.SECONDS));assertEquals(3,count.get())}finally{gate.resume();worker.shutdownNow()}
    }
    @Test fun abandonedPickerPauseIsBoundedAndResumeAllowsNewWork(){
        val gate=HistoryReadGate(150L);gate.pause();val start=System.nanoTime()
        assertThrows(CancellationException::class.java){gate.checkpoint{}}
        val ms=(System.nanoTime()-start)/1_000_000
        assertTrue(ms>=100 && ms<1000);gate.resume();gate.checkpoint{}
    }
    @Test fun realViewModelPreservesFullJobThroughPickerButStopsOrdinaryBackground(){
        val app=org.robolectric.RuntimeEnvironment.getApplication()
        val store=androidx.lifecycle.ViewModelStore()
        val model=androidx.lifecycle.ViewModelProvider(store,androidx.lifecycle.ViewModelProvider.AndroidViewModelFactory(app))[ChatModel::class.java]
        val syntheticJob=kotlinx.coroutines.Job()
        try{
            val field=model.javaClass.getDeclaredField("snapshot$"+"delegate").apply{isAccessible=true}
            @Suppress("UNCHECKED_CAST")
            (field.get(model) as androidx.compose.runtime.MutableState<Snapshot>).value=Snapshot(true,true,setOf("file:write","events:read"))
            val history=model.javaClass.getDeclaredField("historyJob").apply{isAccessible=true};history.set(model,syntheticJob)
            assertTrue(model.beginPicker(null));model.pause();assertSame(syntheticJob,history.get(model));assertTrue(syntheticJob.isActive)
            model.picked(null);model.pause();assertSame(syntheticJob,history.get(model));assertTrue(syntheticJob.isCancelled);assertTrue(syntheticJob.isCompleted)
        }finally{syntheticJob.cancel();store.clear()}
    }
    @Test fun revokedReaderSessionCannotCacheOrDecryptAnotherRecord(){
        val cache=HistoryReadCache();var calls=0
        val reader=cache.reader(true){_,_->calls++;"synthetic"}
        assertEquals("synthetic",reader("one","capture:first"));cache.clear()
        assertThrows(CancellationException::class.java){reader("two","capture:second")}
        assertEquals(1,calls);assertEquals(0,cache.size())
    }
}