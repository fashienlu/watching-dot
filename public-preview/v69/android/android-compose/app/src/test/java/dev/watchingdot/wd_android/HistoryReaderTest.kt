package dev.watchingdot.wd_android

import org.junit.Test
import org.junit.Assert.*
import org.json.JSONObject
import org.json.JSONArray
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.junit.runner.RunWith
import kotlinx.coroutines.CancellationException

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class HistoryReaderTest {
    @Test fun recentReadsBoundedAndFullReusesSharedIconOnLargeHistory(){
        val data=linkedMapOf<String,String>()
        for(page in 0 until 130){
            val first=page*200+1
            val rows=JSONArray()
            for(seq in first until first+200){
                rows.put(JSONObject().put("seq",seq).put("kind","notification").put("source","S").put("app","A"))
                data["capture:S:$seq"]="""{"capture":{"appVersion":1}}"""
            }
            data["inbox-page:$first"]=rows.toString()
        }
        data["source-icon:S:A:1"]="synthetic-icon"
        data["history"]="""{"events":[{"seq":26001,"kind":"attachment","source":"big","attachment":{"name":"qa-file"}}]}"""
        val calls=mutableMapOf<String,Int>()
        val open:(String,String)->String={v,k->calls[k]=(calls[k]?:0)+1;v}
        val started=System.nanoTime()
        val recent=HistoryReader.read(data,open,200)
        val recentMs=(System.nanoTime()-started)/1000000
        check(recent.errors==0 && recent.rows.length()==200)
        assertEquals(26001L,recent.rows.getJSONObject(199).getLong("seq"))
        assertEquals(1,calls.keys.count{it.startsWith("inbox-page:")})
        assertEquals(199,calls.keys.count{it.startsWith("capture:")})
        assertEquals(1,calls["source-icon:S:A:1"])
        val recentCalls=calls.values.sum()
        calls.clear()
        val allStarted=System.nanoTime()
        val full=HistoryReader.read(data,open)
        val fullMs=(System.nanoTime()-allStarted)/1000000
        assertEquals(0,full.errors)
        assertEquals(26001,full.rows.length())
        assertEquals(1,calls["source-icon:S:A:1"])
        assertEquals(130,calls.keys.count{it.startsWith("inbox-page:")})
        assertEquals(26000,calls.keys.count{it.startsWith("capture:")})
        assertEquals(26001L,full.rows.getJSONObject(full.rows.length()-1).getLong("seq"))
        println("synthetic 26001 rows: recentMs="+recentMs+" fullMs="+fullMs+" recent opens="+recentCalls+" full opens="+calls.values.sum()+" icon opens=1 vs 26000 legacy")
    }
    @Test fun malformedOldPageAndRecordDoNotHideRecentFile(){
        val data=mapOf("history" to """{"events":[{"seq":3,"kind":"attachment","source":"big","attachment":{"name":"qa"}}]}""",
            "inbox-page:1" to "not-json","inbox-page:2" to """[{"seq":2,"kind":"notification","source":"S"}]""",
            "capture:S:2" to "bad-metadata")
        val result=HistoryReader.read(data,{v,_->v})
        assertEquals(2,result.errors)
        assertEquals(2,result.rows.length())
        assertEquals(3L,result.rows.getJSONObject(1).getLong("seq"))
        assertEquals(3L,HistoryReader.attachment(data,3){v,_->v}?.getLong("seq"))
    }
    @Test fun currentWinsAndRecentUsesArchiveDespiteOldSentRows(){
        val data=mapOf("history" to """{"events":[{"seq":100,"body":"current"}]}""",
            "sent-history" to """[{"seq":1},{"seq":2},{"seq":3},{"seq":100,"body":"old"}]""",
            "inbox-page:90" to """[{"seq":90}]""","inbox-page:80" to """[{"seq":80},{"seq":89}]""")
        val recent=HistoryReader.read(data,{v,_->v},3)
        assertEquals(listOf(89L,90L,100L),(0 until recent.rows.length()).map{recent.rows.getJSONObject(it).getLong("seq")})
        assertEquals("current",recent.rows.getJSONObject(2).getString("body"))
    }
    @Test fun cancellationDoesNotBecomeCorruptData(){
        val data=mapOf("history" to """{"events":[{"seq":1}]}""")
        var calls=0
        assertThrows(CancellationException::class.java){
            HistoryReader.read(data,{v,_->v},checkpoint={if(++calls>=2)throw CancellationException()})
        }
    }
    @Test fun targetedAttachmentLookupDoesNotDecryptIconsOrOldPages(){
        val data=mapOf("history" to """{"events":[{"seq":500,"kind":"attachment","source":"big","attachment":{"name":"qa"}}]}""",
            "inbox-page:1" to "private synthetic old page","source-icon:S:A:1" to "icon")
        val opened=mutableListOf<String>()
        val row=HistoryReader.attachment(data,500){v,k->opened.add(k);v}
        assertEquals(500L,row?.getLong("seq"))
        assertEquals(listOf("history"),opened)
    }

    @Test fun fullAndIncrementalMergeNeverLosesOldOrNew(){
        val old=listOf(Message(1,false,"old",false),Message(2,false,"earlier",false))
        val latest=listOf(Message(3,false,"new",false),Message(2,false,"correct",false))
        val merged=mergeLoadedMessages(old,latest)
        assertEquals(listOf(3L,2L,1L),merged.map{it.seq})
        assertEquals("correct",merged[1].body)
        assertEquals(merged,mergeLoadedMessages(merged,latest))
    }
    @Test fun capturedMetadataCannotReplaceEventIdentity(){
        val data=mapOf("history" to """{"events":[{"seq":3,"kind":"notification","source":"S"}]}""",
            "capture:S:3" to """{"seq":999,"source":"wrong","kind":"attachment","title":"synthetic"}""")
        val result=HistoryReader.read(data,{v,_->v})
        val row=result.rows.getJSONObject(0)
        assertEquals(3L,row.getLong("seq"))
        assertEquals("S",row.getString("source"))
        assertEquals("notification",row.getString("kind"))
        assertEquals("synthetic",row.getString("title"))
    }

    @Test fun pictureLookupIgnoresWrongSourceAndAvoidsIconDecryption(){
        val data=mapOf("history" to """{"events":[{"seq":6,"kind":"attachment","source":"phone","attachment":{"file_id":"qa"}},{"seq":5,"kind":"attachment","source":"big","attachment":{"file_id":"qa"}}]}""",
            "inbox-page:1" to "not required","source-icon:S:A:1" to "icon")
        val opened=mutableListOf<String>()
        val row=HistoryReader.attachmentById(data,"qa"){v,k->opened.add(k);v}
        assertEquals(5L,row?.getLong("seq"))
        assertEquals(listOf("history"),opened)
    }
    @Test fun olderCursorSkipsNewerArchivesAndBoundsRows(){
        val data=mapOf("history" to """{"events":[{"seq":9}]}""","inbox-page:6" to """[{"seq":6}]""",
            "inbox-page:1" to """[{"seq":1},{"seq":2},{"seq":3}]""","sent-history" to """[{"seq":4},{"seq":5}]""")
        val opened=mutableListOf<String>()
        val page=HistoryReader.read(data,{raw,id->opened+=id;raw},recent=3,before=5)
        assertEquals(listOf(2L,3L,4L),(0 until page.rows.length()).map{page.rows.getJSONObject(it).getLong("seq")})
        assertFalse("inbox-page:6" in opened)
        assertEquals(0,HistoryReader.read(data,{raw,_->raw},recent=3,before=1).rows.length())
    }}
