package dev.watchingdot.wd_android

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import kotlinx.coroutines.*
import java.util.concurrent.atomic.AtomicInteger
import java.security.SecureRandom
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class HistoryCheckpointResumeTest {
    private val key=SecretKeySpec(ByteArray(32){(it+81).toByte()},"AES") // synthetic JVM-only test key
    private val random=SecureRandom()
    private val pair=HistoryCheckpointCodec.pairFingerprint("synthetic-pair-A")
    private val app:Context get()=RuntimeEnvironment.getApplication()
    private fun clean(){app.deleteDatabase(WdHistoryCheckpointStore.DB_NAME)}
    private fun seal(raw:String,p:String):String {val iv=ByteArray(12).also{random.nextBytes(it)};val c=Cipher.getInstance("AES/GCM/NoPadding");c.init(Cipher.ENCRYPT_MODE,key,GCMParameterSpec(128,iv));c.updateAAD(p.toByteArray());return Base64.getEncoder().encodeToString(iv+c.doFinal(raw.toByteArray()))}
    private fun open(cipher:String,p:String):String{val b=Base64.getDecoder().decode(cipher);val c=Cipher.getInstance("AES/GCM/NoPadding");c.init(Cipher.DECRYPT_MODE,key,GCMParameterSpec(128,b.copyOfRange(0,12)));c.updateAAD(p.toByteArray());return c.doFinal(b.copyOfRange(12,b.size)).toString(Charsets.UTF_8)}
    private fun store(p:String=pair,current:()->Boolean={true},maxBuckets:Int=512,maxBytes:Long=32L*1024*1024)=WdHistoryCheckpointStore(app,p,current,::open,::seal,maxBuckets,maxBytes)
    private fun makeData(n:Int):MutableMap<String,String>{
        val data=linkedMapOf<String,String>()
        for(page in 0 until (n+199)/200){val first=1+page*200;val rows=JSONArray();for(seq in first..minOf(n,first+199)){
            rows.put(JSONObject().put("seq",seq).put("kind","notification").put("source","S").put("app","A").put("body","synthetic-body-$seq"))
            val p="capture:S:$seq";data[p]=seal("""{"capture":{"appVersion":1,"state":"posted"},"title":"synthetic-title-$seq"}""",p)
        };val p="inbox-page:$first";data[p]=seal(rows.toString(),p)}
        data["source-icon:S:A:1"]=seal("synthetic-icon","source-icon:S:A:1")
        data["history"]=seal("""{"events":[{"seq":${n+1},"kind":"attachment","source":"big","attachment":{"name":"synthetic-file"}}]}""","history")
        return data
    }
    private fun persisted():Triple<Int,Long,Int>{val file=app.getDatabasePath(WdHistoryCheckpointStore.DB_NAME);return SQLiteDatabase.openDatabase(file.path,null,SQLiteDatabase.OPEN_READONLY).use{db->db.rawQuery("SELECT COUNT(*),COALESCE(SUM(bytes),0),SUM(CASE WHEN sealed LIKE '%synthetic-title%' OR sealed LIKE '%synthetic-body%' THEN 1 ELSE 0 END) FROM verified",null).use{r->r.moveToFirst();Triple(r.getInt(0),r.getLong(1),r.getInt(2))}}}
    @Test fun interrupted26001HistoryResumesFromSealedBucketsAcrossStoreReopen(){
        clean();try{
            val data=makeData(26000);val calls=AtomicInteger();val cold:(String,String)->String={v,p->if(p.startsWith("capture:"))calls.incrementAndGet();open(v,p)}
            val initial=System.nanoTime()
            runBlocking {
                val work=launch(Dispatchers.Default){
                    val ctx=coroutineContext
                    store().use{cp->HistoryReader.read(data,cold,checkpoint={ctx.ensureActive()},checkpoints=cp,progress={done,_->if(done>=11008)ctx.cancel(CancellationException("actual coroutine lifecycle cancellation"))})}
                }
                work.join();assertTrue(work.isCancelled)
            }
            val interruptedCalls=calls.get();val state=persisted();assertTrue(state.first>=40);assertTrue(state.second>0);assertEquals(0,state.third)
            calls.set(0);val started=System.nanoTime();val resumed=store().use{cp->HistoryReader.read(data,cold,checkpoints=cp)};val resumeMs=(System.nanoTime()-started)/1_000_000
            val resumedCalls=calls.get();assertEquals(26001,resumed.rows.length());assertEquals(0,resumed.errors);assertTrue(resumed.checkpointHits>=10000);assertEquals(26000,resumedCalls+resumed.checkpointHits);assertTrue(resumedCalls<16000)
            for(i in 0 until resumed.rows.length())assertEquals((i+1).toLong(),resumed.rows.getJSONObject(i).getLong("seq"))
            assertEquals("synthetic-title-1",resumed.rows.getJSONObject(0).getString("title"));assertEquals("synthetic-title-26000",resumed.rows.getJSONObject(25999).getString("title"));assertEquals("synthetic-file",resumed.rows.getJSONObject(26000).getJSONObject("attachment").getString("name"));assertEquals("synthetic-body-1",resumed.rows.getJSONObject(0).getString("body"));assertEquals("synthetic-icon",resumed.rows.getJSONObject(0).getJSONObject("capture").getString("rgba32"))
            val original=HistoryReader.read(data,::open);assertEquals(original.rows.toString(),resumed.rows.toString());assertEquals(0,persisted().third)
            calls.set(0);val warm=store().use{cp->HistoryReader.read(data,cold,checkpoints=cp)};assertEquals(26000,warm.checkpointHits);assertEquals(0,calls.get());assertEquals(resumed.rows.toString(),warm.rows.toString())
            println("synthetic authenticated 26001: interrupted at 11008, original metadata opens=$interruptedCalls, sealed buckets=${state.first}, bytes=${state.second}; reopen saved=${resumed.checkpointHits} opens=$resumedCalls elapsedJvm=${resumeMs}ms; next reopen saved=${warm.checkpointHits}, opens=${calls.get()}, exact rows; no device timing claim")
        }finally{clean()}
    }
    @Test fun changedCipherIconAndTamperedAggregateFallBackWithoutStaleMetadata(){
        clean();try{
            val data=makeData(600);store().use{HistoryReader.read(data,::open,checkpoints=it)}
            val changed="capture:S:500";data[changed]=seal("""{"capture":{"appVersion":1},"title":"new-canonical"}""",changed)
            data["source-icon:S:A:1"]=seal("fresh-icon","source-icon:S:A:1")
            val refreshed=store().use{HistoryReader.read(data,::open,checkpoints=it)}
            assertEquals("new-canonical",refreshed.rows.getJSONObject(499).getString("title"));assertEquals("fresh-icon",refreshed.rows.getJSONObject(1).getJSONObject("capture").getString("rgba32"));assertEquals(344,refreshed.checkpointHits);assertEquals(0,refreshed.errors)
            val file=app.getDatabasePath(WdHistoryCheckpointStore.DB_NAME);SQLiteDatabase.openDatabase(file.path,null,SQLiteDatabase.OPEN_READWRITE).use{it.execSQL("UPDATE verified SET sealed='bad' WHERE bucket=1")}
            val repaired=store().use{HistoryReader.read(data,::open,checkpoints=it)};assertEquals(344,repaired.checkpointHits);assertEquals(0,repaired.errors);assertEquals(refreshed.rows.toString(),repaired.rows.toString())
            val invalid="capture:S:500";data[invalid]="corrupt-canonical-cipher";val partial=store().use{HistoryReader.read(data,::open,checkpoints=it)};assertEquals(1,partial.errors);assertEquals(601,partial.rows.length());assertFalse(partial.rows.getJSONObject(499).has("title"))
        }finally{clean()}
    }
    @Test fun pairedScopeAndBoundedStoreNeverReuseOtherPairOrKeepPlaintext(){
        clean();try{
            val data=makeData(800);store(maxBuckets=2,maxBytes=1_000_000).use{HistoryReader.read(data,::open,checkpoints=it)}
            val state=persisted();assertEquals(2,state.first);assertTrue(state.second<=1_000_000);assertEquals(0,state.third)
            val other=HistoryCheckpointCodec.pairFingerprint("synthetic-pair-B")
            val next=store(other).use{HistoryReader.read(data,::open,checkpoints=it)};assertEquals(0,next.checkpointHits);assertEquals(800,next.checkpointWrites)
            val denied=store(other,current={false}).use{HistoryReader.read(data,::open,checkpoints=it)};assertEquals(0,denied.checkpointHits);assertEquals(0,denied.checkpointWrites);assertEquals(next.rows.toString(),denied.rows.toString())
            WdHistoryCheckpointStore.clear(app);assertEquals(0,persisted().first)
            assertFalse(HistoryCheckpointCodec.safeMetadata(JSONObject("""{"title":"x","body":"do-not-cache"}""")))
        }finally{clean()}
    }
    @Test fun actualViewModelDoesNotLaunchSecondPageJobUntilCancelledTaskCompletes(){
        val application=RuntimeEnvironment.getApplication();val models=androidx.lifecycle.ViewModelStore();val vm=androidx.lifecycle.ViewModelProvider(models,androidx.lifecycle.ViewModelProvider.AndroidViewModelFactory(application))[ChatModel::class.java]
        val release=CompletableDeferred<Unit>();val entered=CompletableDeferred<Unit>();val parent=Job()
        val worker=CoroutineScope(parent+Dispatchers.Default).launch(start=CoroutineStart.UNDISPATCHED){try{awaitCancellation()}finally{withContext(NonCancellable){entered.complete(Unit);release.await()}}}
        try{parent.cancel();runBlocking{withTimeout(2000){entered.await()}};assertFalse(parent.isCompleted)
            val jobField=vm.javaClass.getDeclaredField("historyJob").apply{isAccessible=true};jobField.set(vm,parent)
            vm.javaClass.getDeclaredField("foregroundWanted").apply{isAccessible=true}.setBoolean(vm,true)
            vm.javaClass.getDeclaredField("cursor").apply{isAccessible=true}.set(vm,100L)
            vm.javaClass.getDeclaredMethod("setSnapshot",Snapshot::class.java).apply{isAccessible=true}.invoke(vm,Snapshot(powered=true,paired=true,scopes=setOf("events:read")))
            assertTrue(vm.snapshot.hasOlder && vm.snapshot.allows("events:read"))
            vm.loadOlder();assertSame(parent,jobField.get(vm));assertFalse(parent.isCompleted)
            val foreground=vm.javaClass.getDeclaredField("foreground").apply{isAccessible=true};foreground.set(vm,parent)
            vm.resume();assertSame(parent,foreground.get(vm));assertFalse(parent.isCompleted)
            vm.pause();assertSame(parent,jobField.get(vm));assertSame(parent,foreground.get(vm));assertFalse(parent.isCompleted)
        }finally{release.complete(Unit);runBlocking{withTimeout(2000){worker.join();parent.join()}};models.clear()}
    }
}