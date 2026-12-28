package dev.watchingdot.wd_android

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import kotlinx.coroutines.CancellationException
import org.json.JSONObject
import java.security.MessageDigest
import java.nio.ByteBuffer

/** A derived cache of verified metadata only. Canonical event pages and original
 * encrypted capture records are never changed, deleted or replaced. */
internal interface HistoryMetadataCheckpoints {
    fun load(bucket:Long,fingerprint:String):String?
    fun store(bucket:Long,fingerprint:String,clear:String):Boolean
}
internal object HistoryCheckpointCodec {
    const val BUCKET_WIDTH=256L
    const val MAX_CLEAR_CHARS=1_000_000
    fun bucket(seq:Long)=(seq-1L)/BUCKET_WIDTH
    private fun hex(bytes:ByteArray)=bytes.joinToString(""){"%02x".format(it)}
    fun pairFingerprint(raw:String)=hex(MessageDigest.getInstance("SHA-256").digest(raw.toByteArray(Charsets.UTF_8)))
    fun fingerprint(values:Map<String,String>):String {
        val digest=MessageDigest.getInstance("SHA-256")
        fun field(s:String){val b=s.toByteArray(Charsets.UTF_8);digest.update(ByteBuffer.allocate(4).putInt(b.size).array());digest.update(b)}
        values.toSortedMap().forEach{(k,v)->field(k);field(v)}
        return hex(digest.digest())
    }
    fun safeMetadata(value:JSONObject):Boolean {
        val texts=setOf("title","notificationType","app")
        if(!value.keys().asSequence().all{it=="capture"||it=="publishedAt"||it in texts})return false
        if(texts.any{value.has(it)&&value.opt(it) !is String}||value.has("publishedAt")&&value.opt("publishedAt") !is Number)return false
        if(!value.has("capture"))return true
        val cap=value.optJSONObject("capture")?:return false
        if(!cap.keys().asSequence().all{it in setOf("key","version","state","appVersion","appLabel")})return false
        if(listOf("key","state","appLabel").any{cap.has(it)&&cap.opt(it) !is String})return false
        return listOf("version","appVersion").all{!cap.has(it)||cap.opt(it) is Number}
    }
    fun encode(values:Map<String,String>):String?=JSONObject(values).toString().takeIf{it.length<=MAX_CLEAR_CHARS}
    fun decode(clear:String,keys:Set<String>):Map<String,String>?=try{
        if(clear.length>MAX_CLEAR_CHARS)null else {
            val json=JSONObject(clear)
            if(json.keys().asSequence().toSet()!=keys)null else keys.associateWith { k->
                val raw=json.get(k) as? String?:error("metadata type");check(safeMetadata(JSONObject(raw)));raw
            }
        }
    }catch(e:CancellationException){throw e}catch(_:Exception){null}
}

/** Process-restart durable only because the derived content is authenticated and
 * encrypted with the same non-exportable Vault key. No message body, API key,
 * raw original ciphertext or plaintext is written here. Scope is also bound to
 * the exact encrypted pairing receipt, not a guess about user identity. */
internal class WdHistoryCheckpointStore(
    c:Context,private val pair:String,private val current:()->Boolean,
    private val decrypt:(String,String)->String,private val encrypt:(String,String)->String,
    private val maxBuckets:Int=512,private val maxBytes:Long=32L*1024*1024
):SQLiteOpenHelper(c.applicationContext,DB_NAME,null,1),HistoryMetadataCheckpoints {
    companion object {
        const val DB_NAME="wd-history-verified-cache-v1.db"
        private const val ENTRY_MAX=1_500_000
        private val HEX64=Regex("[0-9a-f]{64}")
        fun clear(c:Context){
            val file=c.getDatabasePath(DB_NAME)
            if(!file.isFile)return
            runCatching{SQLiteDatabase.openDatabase(file.path,null,SQLiteDatabase.OPEN_READWRITE).use{it.delete("verified",null,null)}}
        }
    }
    init{require(pair.matches(HEX64)&&maxBuckets>0&&maxBytes>0)}
    override fun onCreate(db:SQLiteDatabase){db.execSQL("CREATE TABLE verified(pair TEXT NOT NULL,bucket INTEGER NOT NULL,fingerprint TEXT NOT NULL,sealed TEXT NOT NULL,bytes INTEGER NOT NULL,PRIMARY KEY(pair,bucket))")}
    override fun onUpgrade(db:SQLiteDatabase,old:Int,new:Int){db.execSQL("DROP TABLE IF EXISTS verified");onCreate(db)}
    private var pruned=false
    private fun database():SQLiteDatabase{
        val db=writableDatabase
        if(!pruned){db.delete("verified","pair<>?",arrayOf(pair));pruned=true}
        return db
    }
    private fun purpose(bucket:Long,fingerprint:String)="history-metadata-checkpoint:v1:$pair:$bucket:$fingerprint"
    override fun load(bucket:Long,fingerprint:String):String? {
        require(bucket>=0L&&fingerprint.matches(HEX64))
        if(!current())return null
        return try{
            val cipher=database().query("verified",arrayOf("sealed","bytes"),"pair=? AND bucket=? AND fingerprint=?",arrayOf(pair,bucket.toString(),fingerprint),null,null,null,"1").use{r->
                if(!r.moveToFirst()||r.getLong(1)>ENTRY_MAX)return null
                r.getString(0).takeIf{it.length<=ENTRY_MAX}?:return null
            }
            if(current())decrypt(cipher,purpose(bucket,fingerprint)).takeIf{it.length<=HistoryCheckpointCodec.MAX_CLEAR_CHARS}?.also{WdSyncDiag.event("conversation-checkpoint-hit",count=1)} else null
        }catch(e:CancellationException){throw e}catch(_:Exception){null}
    }
    override fun store(bucket:Long,fingerprint:String,clear:String):Boolean {
        require(bucket>=0L&&fingerprint.matches(HEX64))
        if(clear.length>HistoryCheckpointCodec.MAX_CLEAR_CHARS||!current())return false
        return try{
            val cipher=encrypt(clear,purpose(bucket,fingerprint))
            val size=cipher.toByteArray(Charsets.UTF_8).size
            if(size>ENTRY_MAX||size.toLong()>maxBytes||!current())return false
            val db=database();var retained=true;db.beginTransaction()
            try{
                if(!current())return false
                val row=ContentValues().apply{put("pair",pair);put("bucket",bucket);put("fingerprint",fingerprint);put("sealed",cipher);put("bytes",size)}
                check(db.insertWithOnConflict("verified",null,row,SQLiteDatabase.CONFLICT_REPLACE)>=0)
                while(true){
                    val cap=db.rawQuery("SELECT COUNT(*),COALESCE(SUM(bytes),0) FROM verified",null).use{r->r.moveToFirst();r.getLong(0) to r.getLong(1)}
                    if(cap.first<=maxBuckets&&cap.second<=maxBytes)break
                    val oldest=db.rawQuery("SELECT MIN(bucket) FROM verified",null).use{r->r.moveToFirst();r.getLong(0)}
                    check(db.delete("verified","pair=? AND bucket=?",arrayOf(pair,oldest.toString()))>0)
                    if(oldest==bucket)retained=false
                }
                db.setTransactionSuccessful()
            }finally{db.endTransaction()}
            if(retained)WdSyncDiag.event("conversation-checkpoint-written",count=1)
            retained
        }catch(e:CancellationException){throw e}catch(_:Exception){false}
    }
}