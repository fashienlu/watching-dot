package dev.watchingdot.wd_android

import org.json.JSONArray
import org.json.JSONObject
import kotlinx.coroutines.CancellationException

internal data class HistoryReadResult(val rows:JSONArray,val errors:Int,val checkpointHits:Int=0,val checkpointWrites:Int=0)

/** Read one immutable encrypted snapshot, outside network/capture lock.
 *  Recent mode loads current pages first; full mode keeps all non-corrupt history. */
internal object HistoryReader {
    fun attachment(snapshot:Map<String,*>,seq:Long,open:(String,String)->String):JSONObject? {
        require(seq>0)
        return lookup(snapshot,seq,open){it.optLong("seq")==seq}
    }
    fun attachmentById(snapshot:Map<String,*>,id:String,open:(String,String)->String):JSONObject? {
        require(id.isNotBlank())
        return lookup(snapshot,null,open){it.optJSONObject("attachment")?.optString("file_id")==id}
    }
    private fun lookup(snapshot:Map<String,*>,seq:Long?,open:(String,String)->String,match:(JSONObject)->Boolean):JSONObject? {
        fun page(key:String,inbox:Boolean=false):JSONObject? {
            val raw=snapshot[key] as? String?:return null
            val rows=if(inbox)JSONObject(open(raw,key)).getJSONArray("events") else JSONArray(open(raw,key))
            return (0 until rows.length()).asSequence().mapNotNull{rows.optJSONObject(it)}
                .firstOrNull{it.optString("kind")=="attachment" && it.optString("source")=="big" && match(it)}
        }
        fun safePage(key:String,inbox:Boolean=false):JSONObject?=try{page(key,inbox)}catch(e:CancellationException){throw e}catch(_:Exception){null}
        safePage("history",true)?.let{return it}
        for(key in snapshot.keys.filter{it.startsWith("inbox-page:")}.sortedByDescending{it.removePrefix("inbox-page:").toLongOrNull()?:0}){
            if(seq!=null && (key.removePrefix("inbox-page:").toLongOrNull()?:Long.MAX_VALUE)>seq)continue
            safePage(key)?.let{return it}
        }
        return null
    }
    fun read(snapshot:Map<String,*>,open:(String,String)->String,recent:Int?=null,checkpoint:()->Unit={},checkpoints:HistoryMetadataCheckpoints?=null,before:Long?=null,progress:(Int,Int)->Unit={_,_->}):HistoryReadResult{
        require(recent==null || recent>0)
        var errors=0
        val bySeq=sortedMapOf<Long,JSONObject>()
        val icons=mutableMapOf<String,String?>()
        fun stored(key:String):String?=snapshot[key] as? String
        fun <T> attempt(block:()->T):T?=try{checkpoint();block()}catch(e:CancellationException){throw e}catch(_:Exception){errors++;null}
        fun group(key:String,purpose:String=key,objectPage:Boolean=false):JSONArray? {
            if(!snapshot.containsKey(key))return null
            return attempt {
                val raw=open(checkNotNull(stored(key)),purpose)
                if(objectPage)JSONObject(raw).getJSONArray("events") else JSONArray(raw)
            }
        }
        fun merge(rows:JSONArray?,overwrite:Boolean=false){
            if(rows==null)return
            for(i in 0 until rows.length()){
                checkpoint()
                val row=rows.optJSONObject(i)
                val seq=row?.optLong("seq",0L)?:0L
                if(seq<=0){errors++;continue}
                if(before!=null && seq>=before)continue
                if(!overwrite && bySeq.containsKey(seq))continue
                bySeq[seq]=checkNotNull(row)
            }
        }
        // Current inbox has priority over sent-history, then descending archive pages.
        merge(group("history",objectPage=true))
        merge(group("sent-history","sent-history:v1"))
        val archives=snapshot.keys.mapNotNull{key->
            if(key.startsWith("inbox-page:"))key.removePrefix("inbox-page:").toLongOrNull()?.let{it to key} else null
        }.sortedByDescending{it.first}
        for((start,key) in archives){
            if(before!=null && start>=before)continue
            checkpoint()
            // Always inspect enough newest archive pages to cover recent inbox rows;
            // sent-history may otherwise mask a newer incoming archive. Current inbox
            // is chronological; archive keys are their first sequence.
            merge(group(key))
            if(recent!=null && bySeq.size>=recent && bySeq.keys.toList().takeLast(recent).first()>=start)break
        }
        val selected=if(recent==null)bySeq.values.toList() else bySeq.values.toList().takeLast(recent)
        var enriched=0
        var checkpointHits=0
        var checkpointWrites=0
        progress(0,selected.size)
        val groups=if(recent==null && checkpoints!=null)selected.asReversed().groupBy{HistoryCheckpointCodec.bucket(it.getLong("seq"))}
            else mapOf(0L to selected.asReversed())
        fun captureName(row:JSONObject)="capture:"+row.optString("source")+":"+row.optLong("seq")
        for((bucket,rows) in groups){
            checkpoint()
            val encrypted=linkedMapOf<String,String>()
            var eligible=recent==null&&checkpoints!=null
            if(eligible){for(row in rows){
                checkpoint()
                if(row.optString("kind")!="notification")continue
                val name=captureName(row)
                if(snapshot.containsKey(name))stored(name)?.let{encrypted[name]=it}?:run{eligible=false}
            }}
            val fingerprint=if(eligible&&encrypted.isNotEmpty())HistoryCheckpointCodec.fingerprint(encrypted) else null
            val verified=if(fingerprint!=null)try{
                checkpoints?.load(bucket,fingerprint)?.let{HistoryCheckpointCodec.decode(it,encrypted.keys)}
            }catch(e:CancellationException){throw e}catch(_:Exception){null}else null
            if(verified!=null)checkpointHits+=verified.size
            val newlyVerified=linkedMapOf<String,String>()
            var complete=true
            for(row in rows){
                checkpoint()
                if(enriched>0 && enriched%256==0)progress(enriched,selected.size)
                enriched++
                if(row.optString("kind")!="notification")continue
                val name=captureName(row)
                if(!snapshot.containsKey(name))continue
                val meta=attempt{
                    val raw=verified?.get(name)?:open(checkNotNull(stored(name)),name)
                    val parsed=JSONObject(raw)
                    if(fingerprint!=null&&verified==null){
                        if(HistoryCheckpointCodec.safeMetadata(parsed))newlyVerified[name]=raw else complete=false
                    }
                    parsed
                }
                if(meta==null){complete=false;continue}
                val applied=attempt{
                for(field in listOf("capture","title","notificationType","publishedAt"))if(meta.has(field))row.put(field,meta.get(field))
                if(row.optString("app").isBlank() && meta.has("app"))row.put("app",meta.get("app"))
                val cap=meta.optJSONObject("capture")
                if(cap!=null){
                    val iconKey="source-icon:"+row.optString("source")+":"+row.optString("app")+":"+cap.optLong("appVersion",-1)
                    if(snapshot.containsKey(iconKey)){
                        if(!icons.containsKey(iconKey))icons[iconKey]=attempt{open(checkNotNull(stored(iconKey)),iconKey)}
                        icons[iconKey]?.let{cap.put("rgba32",it)}
                    }
                }
                true
                }
                if(applied==null)complete=false
            }
            // Entire bucket authenticated before writing a single sealed derivative.
            if(fingerprint!=null&&verified==null&&complete&&newlyVerified.keys==encrypted.keys){
                checkpoint()
                val clear=HistoryCheckpointCodec.encode(newlyVerified)
                if(clear!=null&&try{checkpoints?.store(bucket,fingerprint,clear)==true}catch(e:CancellationException){throw e}catch(_:Exception){false})checkpointWrites+=newlyVerified.size
            }
        }
        progress(selected.size,selected.size)
        return HistoryReadResult(JSONArray(selected),errors,checkpointHits,checkpointWrites)
    }
}
