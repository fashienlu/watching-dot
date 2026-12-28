package dev.watchingdot.wd_android

import android.content.SharedPreferences
import org.json.JSONObject

internal object NoticePayload {
    fun legacy(req:JSONObject):JSONObject? {
        val copy=JSONObject(req.toString())
        val body=copy.optJSONObject("body")?:return null
        if(body.optString("kind")!="notification" || !body.has("publishedAt"))return null
        val title=body.optString("title")
        val text=body.optString("body")
        body.remove("title");body.remove("publishedAt");body.remove("notificationType")
        if(title.isNotBlank()&&title!=text)body.put("body",bounded(title+"\n"+text))
        return copy
    }
    fun bounded(text:String):String {
        if(text.toByteArray().size<=16384)return text
        var end=0
        var left=16384
        while(end<text.length){
            val cp=text.codePointAt(end)
            left-=when {cp<128->1;cp<2048->2;cp<65536->3;else->4}
            if(left<0)break
            end+=Character.charCount(cp)
        }
        return text.substring(0,end)
    }
}

// Caller serializes delivery with history refresh. Keep the exact bytes for retries.
internal class AckJournal(private val p:SharedPreferences,
    private val seal:(String,String)->String=Vault::seal,
    private val open:(String,String)->String=Vault::open) {
    fun deliver(device:String,seq:Long,id:String,send:(String)->JSONObject,publish:()->String){
        val marker="wd-confirmed-$device"
        if(seq<=p.getLong(marker,0L))return
        val journal="wd-ack:$device:$seq"
        val body=p.getString(journal,null)?.let{open(it,journal)}?:publish().also{
            check(p.edit().putString(journal,seal(it,journal)).commit())
        }
        val receipt=send(body)
        check(receipt.getString("id")==id && receipt.getString("source")==device &&
            receipt.getString("target")=="big" && receipt.getString("kind")=="text" && receipt.getLong("seq")>0)
        check(p.edit().putLong(marker,seq).remove(journal).commit())
    }
}