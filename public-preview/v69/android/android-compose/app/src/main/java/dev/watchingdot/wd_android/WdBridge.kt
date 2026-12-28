package dev.watchingdot.wd_android
import com.watchingdotmobile.MainActivity
import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.app.job.JobService
import android.app.job.JobParameters
import android.content.ComponentName
import android.content.Context
import kotlinx.coroutines.launch
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import android.os.Build
import android.util.Base64
import org.json.JSONObject
import org.json.JSONArray
import java.net.URI
import java.util.UUID
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import javax.net.ssl.HttpsURLConnection
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.io.InputStream

object WdBridge {
    init { System.loadLibrary("wd_android_core") }
    @JvmStatic private external fun rust(command: ByteArray, blob: ByteArray): ByteArray
    fun core(command: JSONObject, blob: ByteArray = byteArrayOf()): JSONObject =
      JSONObject(rust(command.toString().toByteArray(Charsets.UTF_8),blob).toString(Charsets.UTF_8))
       .also { if(it.has("error")) error("无效的数据") }
    fun command(op:String)=JSONObject().put("op",op)
}
internal object Vault {
    private const val alias="wd-credentials-history-v1"
    @Synchronized private fun key(): SecretKey {
        val ks=KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(alias,null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES,"AndroidKeyStore").run{
            init(KeyGenParameterSpec.Builder(alias,KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
            generateKey()
        }
    }
    fun seal(text:String,purpose:String):String {
        val c=Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE,key());updateAAD(purpose.toByteArray())}
        return Base64.encodeToString(c.iv+c.doFinal(text.toByteArray(Charsets.UTF_8)),Base64.NO_WRAP)
    }
    fun open(text:String,purpose:String):String=openUsingKey(text,purpose,key())
    // Each history operation lazily retrieves one non-exportable KeyStore handle.
    // Cipher, IV and AAD are still fresh per encrypted value; no shared Cipher.
    fun historyOpener():(String,String)->String {
        val handle by lazy(LazyThreadSafetyMode.NONE){key()}
        return {text,purpose->openUsingKey(text,purpose,handle)}
    }
    private fun openUsingKey(text:String,purpose:String,handle:SecretKey):String {
        val b=Base64.decode(text,Base64.NO_WRAP)
        check(b.size>28)
        return Cipher.getInstance("AES/GCM/NoPadding").run{
            init(Cipher.DECRYPT_MODE,handle,GCMParameterSpec(128,b.copyOfRange(0,12)));updateAAD(purpose.toByteArray());doFinal(b.copyOfRange(12,b.size)).toString(Charsets.UTF_8)
        }
    }
}
internal class Queue(c:Context,private val sealPayload:(String,String)->String=Vault::seal):SQLiteOpenHelper(c,"wd-outbox.db",null,1) {
    override fun onCreate(db:SQLiteDatabase){db.execSQL("CREATE TABLE outbox(id TEXT PRIMARY KEY, payload TEXT NOT NULL)")}
    override fun onUpgrade(db:SQLiteDatabase,old:Int,new:Int){error("migration required")}
    fun capture(key:String,fingerprint:String,removed:Boolean,build:(Long,String)->Pair<String,JSONObject>):Boolean {
        val db=writableDatabase
        db.beginTransaction()
        try {
            db.execSQL("CREATE TABLE IF NOT EXISTS capture_head(k TEXT PRIMARY KEY,rev INTEGER NOT NULL,fp TEXT NOT NULL,state TEXT NOT NULL)")
            var revision=0L
            var previous:String?=null
            db.rawQuery("SELECT rev,fp,state FROM capture_head WHERE k=?",arrayOf(key)).use {
                if(it.moveToFirst()){
                    revision=it.getLong(0);previous=it.getString(2)
                    if(it.getString(1)==fingerprint || (removed && previous=="removed"))return true
                }
            }
            if(db.rawQuery("SELECT count(*) FROM outbox",null).use{it.moveToFirst();it.getInt(0)}>=512)return false
            val state=NativeCapture.state(previous,removed)
            val (id,payload)=build(++revision,state)
            db.execSQL("INSERT INTO outbox VALUES(?,?)",arrayOf(id,sealPayload(payload.toString(),"outbox:$id")))
            db.execSQL("INSERT OR REPLACE INTO capture_head VALUES(?,?,?,?)",arrayOf(key,revision,fingerprint,state))
            db.setTransactionSuccessful()
            return true
        } finally { db.endTransaction() }
    }
    fun page():List<Pair<String,String>> = readableDatabase.rawQuery("SELECT id,payload FROM outbox ORDER BY rowid LIMIT 40",null).use{
        val list=mutableListOf<Pair<String,String>>()
        while(it.moveToNext())list.add(it.getString(0) to it.getString(1));list
    }
    fun count():Int=readableDatabase.rawQuery("SELECT count(*) FROM outbox",null).use{it.moveToFirst();it.getInt(0)}
    fun ack(id:String){ writableDatabase.delete("outbox","id=?",arrayOf(id)) }

}
internal object WdClient {
    private val guard=SyncMonitor()
    private fun android.content.SharedPreferences.Editor.trackedCommit()=guard.stage(LockStage.COMMIT){commit()}
    private fun prefs(c:Context)=c.getSharedPreferences("wd-secure",Context.MODE_PRIVATE)
    private fun cfg(c:Context):JSONObject?=prefs(c).getString("pair",null)?.let{JSONObject(Vault.open(it,"pair"))}
    fun settings(c:Context):String {
        val conf=cfg(c)
        return JSONObject().put("paired",conf!=null).put("configured",conf?.optString("endpoint")?:"").put("overflow",prefs(c).getBoolean("overflow",false))
            .put("lastSyncAt",prefs(c).getLong("lastSyncAt",0L)).put("defaultEndpoint",WdMesh.DEFAULT_ENDPOINT).put("scopes",conf?.optJSONArray("scopes")?:JSONArray()).toString()
    }
    private fun base(text:String):URI = PublicEnrollmentPolicy.origin(text)
    fun readBounded(input:InputStream,max:Int):ByteArray=input.use{
        val out=java.io.ByteArrayOutputStream()
        val buf=ByteArray(8192)
        while(true){val n=it.read(buf);if(n<0)break;if(out.size()+n>max)error("内容超出大小限制");out.write(buf,0,n)}
        out.toByteArray()
    }
    internal class TransportError(val code:Int, val retryAt:Long = 0L):Exception("HTTP $code")
    internal class NotEnrolled:IllegalStateException()
    internal class ScopeDenied:IllegalStateException()

    private fun call(c:Context,base:String,authorization:String?,request:JSONObject,raw:ByteArray?=null,download:Boolean=false,pin:String="",maxResponse:Int=if(download)WdAttachmentRead.MAX_V1_BYTES else 2_000_000,serverClock:((Long)->Unit)?=null,wakeGeneration:Long?=null):ByteArray {
        try { Delivery.checkAllowed(prefs(c),System.currentTimeMillis()) }
        catch(e:TransportError){WdSyncDiag.event("rate-limited",status=e.code);throw e}
        val path=request.getString("path")
        require(path.startsWith("/api/wd/v1/") && PublicEnrollmentPolicy.sameOrigin(base(base),base(base).resolve(path)))
        val conn=base(base).resolve(path).toURL().openConnection(java.net.Proxy.NO_PROXY) as HttpsURLConnection
        val diagStart=WdSyncDiag.now()
        val file=FileTransportPolicy.file(path,request.getString("method"),raw!=null,download)
        val diagRoute=if(file)if(raw!=null)"file-upload" else "file-download" else WdSyncDiag.route(path)
        var deadline:FileTransportPolicy.Deadline?=null
        var stage="connect"
        WdSyncDiag.event("http-$diagRoute-start")
        try {
            WdPower.enter(c,conn)
            if(path.startsWith("/api/wd/v1/device/wake?"))WdMessagingService.enter(conn,checkNotNull(wakeGeneration))
            // A pin substitutes only for CA-chain trust. Keep platform hostname verification.
            conn.sslSocketFactory=WdTls.socketFactory(PublicEnrollmentPolicy.fingerprint(pin))
            conn.instanceFollowRedirects=false
            if(serverClock!=null)conn.useCaches=false
            FileTransportPolicy.configure(conn,path,file)
            if(file)deadline=FileTransportPolicy.deadline(conn)
            conn.requestMethod=request.getString("method")
            conn.setRequestProperty("Accept",if(download)"application/octet-stream" else "application/json")
            authorization?.let{conn.setRequestProperty("Authorization","Bearer $it")}
            if(path.startsWith("/api/wd/v1/device/direct"))conn.useCaches=false
            if(path.startsWith("/api/wd/v1/device/clipboard-")){
                conn.useCaches=false
                request.optString("clipSession").takeIf{it.matches(Regex("[a-f0-9]{64}"))}
                    ?.let{conn.setRequestProperty("X-WD-Clip-Session",it)}
            }
            val data=raw?:request.optJSONObject("body")?.toString()?.toByteArray(Charsets.UTF_8)
            if(data!=null) {
                conn.setRequestProperty("Content-Type",if(raw!=null)"application/octet-stream" else "application/json")
                if(raw!=null)conn.setRequestProperty("X-WD-File-Meta",request.getString("fileMeta"))
                conn.doOutput=true;conn.setFixedLengthStreamingMode(data.size)
                if(file){
                    stage="open-write"
                    conn.outputStream.use{stream->
                        stage="write"
                        WdSyncDiag.event("http-$diagRoute-write-start",WdSyncDiag.now()-diagStart,count=data.size)
                        for(offset in data.indices step 65536){
                            deadline?.check()
                            WdPower.requireOn(c)
                            stream.write(data,offset,minOf(65536,data.size-offset))
                        }
                    }
                    WdSyncDiag.event("http-$diagRoute-write-finished",WdSyncDiag.now()-diagStart,count=data.size)
                }else conn.outputStream.use{it.write(data)}
            }
            deadline?.check()
            stage="response"
            wakeGeneration?.let{WdMessagingService.ensureCurrent(it)}
            val status=conn.responseCode
            WdSyncDiag.event("http-$diagRoute-response",WdSyncDiag.now()-diagStart,status=status)
            if(status==200 && authorization!=null)serverClock?.invoke(conn.date)
            Delivery.rememberLimit(prefs(c), status, conn.getHeaderField("Retry-After"), System.currentTimeMillis())
            WdPower.requireOn(c)
            if(status !in 200..299)throw TransportError(status, prefs(c).getLong(Delivery.RETRY_KEY, 0L))

            if(status==204){
                if(path=="/api/wd/v1/device/clipboard-content"&&request.optJSONObject("body")?.has("sendId")==true){
                    check(conn.getHeaderField("X-WD-Clip-Receipt")?.matches(Regex("[0-9a-f]{64}"))==true)
                }
                return ByteArray(0)
            }
            if(download)check(conn.contentType?.substringBefore(';')=="application/octet-stream"){"服务器未返回附件"}
            stage="read"
            val bytes=readBounded(conn.inputStream,maxResponse)
            deadline?.check()
            WdPower.requireOn(c)
            if(file)WdSyncDiag.event("http-$diagRoute-read-finished",WdSyncDiag.now()-diagStart,count=bytes.size)
            return bytes
        } catch(e:java.io.IOException){
            if(file)WdSyncDiag.event("http-$diagRoute-stage-"+stage,WdSyncDiag.now()-diagStart)
            WdSyncDiag.event("http-$diagRoute-"+when(e){is java.net.SocketTimeoutException->"timeout";is javax.net.ssl.SSLException->"tls";else->"io"},WdSyncDiag.now()-diagStart)
            throw e
        } finally{deadline?.close();WdMessagingService.leave(conn);WdPower.leave(conn);conn.disconnect()}
    }
    // Cookie session is memory-only, bound to the existing paired private HTTPS endpoint.
    private data class ConsoleSession(val endpoint:String,val device:String,val cookie:String,val form:String,val time:Long)
    private val consoleLock=Any()
    private var consoleSession:ConsoleSession?=null
    private data class ConsoleResponse(val status:Int,val bytes:ByteArray,val cookies:List<String>,val contentType:String?)
    private fun consoleHttp(c:Context,conf:JSONObject,path:String,method:String,cookies:String="",body:ByteArray?=null,contentType:String?=null,csrf:String?=null,bootstrap:Boolean=false):ConsoleResponse {
        WdPower.requireOn(c)
        val address=base(conf.getString("endpoint"))
        val target=address.resolve(path)
        require(PublicEnrollmentPolicy.sameOrigin(address,target))
        val conn=target.toURL().openConnection(java.net.Proxy.NO_PROXY) as HttpsURLConnection
        try{
            WdPower.enter(c,conn)
            conn.sslSocketFactory=WdTls.socketFactory(PublicEnrollmentPolicy.fingerprint(conf.getString("pin")))
            conn.instanceFollowRedirects=false;conn.useCaches=false;conn.connectTimeout=5000;conn.readTimeout=when{path.endsWith("/virtual/check")->46000;path.endsWith("/reconnect")->13000;else->9000}
            conn.requestMethod=method
            conn.setRequestProperty("Accept",if(path=="/wd")"text/html" else "application/json")
            if(bootstrap)conn.setRequestProperty("Authorization","Bearer "+conf.getString("token"))
            if(cookies.isNotEmpty())conn.setRequestProperty("Cookie",cookies)
            csrf?.let{conn.setRequestProperty("X-WD-CSRF",it)}
            if(body!=null){conn.doOutput=true;conn.setRequestProperty("Content-Type",checkNotNull(contentType));conn.setFixedLengthStreamingMode(body.size);conn.outputStream.use{it.write(body)}}
            val status=conn.responseCode
            val setCookies=conn.headerFields.entries.filter{it.key?.equals("Set-Cookie",ignoreCase=true)==true}.flatMap{it.value}
            if(status !in 200..299)throw TransportError(status)
            val bytes=if(status==204||path=="/wd")ByteArray(0) else readBounded(conn.inputStream,2_000_000)
            WdPower.requireOn(c)
            return ConsoleResponse(status,bytes,setCookies,conn.contentType)
        }finally{WdPower.leave(conn);conn.disconnect()}
    }
    private fun consoleCookie(headers:List<String>,name:String):String {
        val matches=headers.map{it.substringBefore(';').trim()}.filter{it.startsWith("$name=")}
        require(matches.size==1){"Big 未签发所需控制台凭据"}
        return matches.single().substringAfter('=').also{require(it.matches(Regex("[A-Za-z0-9_-]{40,60}")))}
    }
    private fun consoleAuth(c:Context,conf:JSONObject):ConsoleSession {
        val endpoint=conf.getString("endpoint");val device=conf.getString("device")
        val now=android.os.SystemClock.elapsedRealtime()
        val old=consoleSession?.takeIf{it.endpoint==endpoint&&it.device==device&&now-it.time in 0L..3300000L}
        if(old!=null)return old
        val r=consoleHttp(c,conf,"/api/wd/v1/mobile-console-session","POST",bootstrap=true)
        check(r.status==204)
        val session=consoleCookie(r.cookies,"__Host-wd-rust")
        // Authorized HTML endpoint only establishes CSRF via headers; native UI never loads/renders HTML.
        val form=consoleCookie(consoleHttp(c,conf,"/wd","GET","__Host-wd-rust=$session").cookies,"__Host-wd-rust-form")
        return ConsoleSession(endpoint,device,session,form,now).also{consoleSession=it}
    }
    internal fun console(c:Context,method:String,path:String,fields:Map<String,String> = emptyMap()):JSONObject=synchronized(consoleLock){
        require(WdConsolePolicy.allowed(method,path))
        val conf=scoped(c,"events:read")
        val sess=consoleAuth(c,conf)
        val cookie="__Host-wd-rust="+sess.cookie+"; __Host-wd-rust-form="+sess.form
        val body=when(method){
            "POST" -> (fields+("form_token" to sess.form)).entries.joinToString("&"){java.net.URLEncoder.encode(it.key,"UTF-8")+"="+java.net.URLEncoder.encode(it.value,"UTF-8")}.toByteArray(Charsets.UTF_8)
            "PUT" -> JSONObject().put("enabled",fields.getValue("enabled").toBooleanStrict()).toString().toByteArray(Charsets.UTF_8)
            else -> null
        }
        try{
            json(consoleHttp(c,conf,path,method,cookie,body,if(method=="PUT")"application/json" else "application/x-www-form-urlencoded",if(method=="PUT")sess.form else null).bytes)
        }catch(e:TransportError){
            if(e.code==401||e.code==403)consoleSession=null
            // Never retry a control mutation. Server authority stays the final arbiter.
            throw e
        }
    }
    // Read-only native media transport. Only paired origin, owner session, fixed
    // routes and bounded bytes. Never export the cookie to a player or redirect.
    internal data class MediaTarget(val uri:URI,val device:String,val ticket:Long)
    internal fun mediaTarget(c:Context,path:String):MediaTarget {
        val ticket=WdPower.ticket(c)
        return WdPower.during(c,ticket){
            val conf=scoped(c,"events:read")
            val origin=base(conf.getString("endpoint"))
            MediaTarget(WdMediaPolicy.authorize(origin,origin.resolve(path)),conf.getString("device"),ticket)
        }
    }
    internal fun mediaRead(c:Context,target:MediaTarget,requested:URI,position:Long=0,length:Long=-1,archiveTotal:Long=0):ByteArray =
        WdPower.during(c,target.ticket){
            val conf=scoped(c,"events:read")
            val origin=base(conf.getString("endpoint"))
            check(conf.getString("device")==target.device)
            WdMediaPolicy.authorize(origin,target.uri)
            val route=WdMediaPolicy.authorize(origin,requested)
            val archive=WdMediaPolicy.archive(route)
            // A playback instance may only read its selected archive or live route family.
            check(if(archive)route==target.uri&&archiveTotal>0L else
                !WdMediaPolicy.archive(target.uri)&&route.rawPath.substringBeforeLast('/')==target.uri.rawPath.substringBeforeLast('/'))
            val sess=synchronized(consoleLock){consoleAuth(c,conf)}
            val conn=route.toURL().openConnection(java.net.Proxy.NO_PROXY) as HttpsURLConnection
            try{
                WdPower.enter(c,conn)
                conn.sslSocketFactory=WdTls.socketFactory(PublicEnrollmentPolicy.fingerprint(conf.getString("pin")))
                conn.instanceFollowRedirects=false;conn.useCaches=false
                conn.connectTimeout=5000;conn.readTimeout=9000
                conn.requestMethod="GET"
                conn.setRequestProperty("Cookie","__Host-wd-rust="+sess.cookie+"; __Host-wd-rust-form="+sess.form)
                conn.setRequestProperty("Accept-Encoding","identity")
                if(archive)conn.setRequestProperty("Range",WdMediaPolicy.range(position,length))
                val status=conn.responseCode
                if(status==401||status==403)synchronized(consoleLock){if(consoleSession===sess)consoleSession=null}
                if(status!=(if(archive)206 else 200))throw TransportError(status)
                val type=conn.contentType?.substringBefore(';')
                val limit=if(archive){
                    check(type=="video/mp4")
                    WdMediaPolicy.verifyRange(status,conn.getHeaderField("Content-Range"),conn.contentLengthLong,position,length,archiveTotal)
                }else{
                    val expected=when{
                        route.rawPath.endsWith(".m3u8")->"application/vnd.apple.mpegurl"
                        route.rawPath.endsWith(".m4s")->"video/iso.segment"
                        else->"video/mp4"
                    }
                    check(type==expected)
                    WdMediaPolicy.hlsLimit(route).also{check(conn.contentLengthLong<=it)}
                }
                val bytes=readBounded(conn.inputStream,limit.toInt())
                check(bytes.isNotEmpty()&&(!archive||bytes.size.toLong()==limit)&&
                    (conn.contentLengthLong<0||bytes.size.toLong()==conn.contentLengthLong))
                WdPower.requireOn(c);bytes
            }finally{WdPower.leave(conn);conn.disconnect()}
        }


    // File transfer through the same authenticated TLS endpoint; bounded streaming, no global cookie handler.
    internal fun consoleFile(c:Context,path:String,uri:android.net.Uri,upload:Boolean,expected:Long?=null):Long=synchronized(consoleLock){
        require(WdConsolePolicy.fileRoute(path,upload)&&uri.scheme=="content")
        val conf=scoped(c,"events:read")
        val sess=consoleAuth(c,conf)
        val address=base(conf.getString("endpoint"))
        val target=address.resolve(path)
        require(PublicEnrollmentPolicy.sameOrigin(address,target))
        val conn=target.toURL().openConnection(java.net.Proxy.NO_PROXY) as HttpsURLConnection
        val limit=if(path.startsWith("/api/device-files/"))16L*1024*1024 else Long.MAX_VALUE
        try{
            WdPower.enter(c,conn)
            conn.sslSocketFactory=WdTls.socketFactory(PublicEnrollmentPolicy.fingerprint(conf.getString("pin")))
            conn.instanceFollowRedirects=false;conn.useCaches=false;conn.connectTimeout=5000;conn.readTimeout=15000
            conn.setRequestProperty("Cookie","__Host-wd-rust="+sess.cookie+"; __Host-wd-rust-form="+sess.form)
            if(upload){
                val data=checkNotNull(c.contentResolver.openInputStream(uri)).use{readBounded(it,limit.toInt())}
                conn.requestMethod="POST";conn.setRequestProperty("Content-Type","application/octet-stream");conn.setRequestProperty("X-Console-Form",sess.form)
                conn.doOutput=true;conn.setFixedLengthStreamingMode(data.size);conn.outputStream.use{it.write(data)}
                if(conn.responseCode !in 200..299)throw TransportError(conn.responseCode)
                val r=json(readBounded(conn.inputStream,32_768));val expectedName=java.net.URLDecoder.decode(path.substringAfter("&name=").substringBefore("&"),"UTF-8");check(r.optBoolean("ok")&&r.optString("name")==expectedName)
                data.size.toLong()
            }else{
                conn.requestMethod="GET";conn.setRequestProperty("Accept","application/octet-stream")
                if(conn.responseCode !in 200..299)throw TransportError(conn.responseCode)
                check(conn.contentType?.substringBefore(';')=="application/octet-stream")
                val declared=conn.contentLengthLong
                check(declared<0||declared<=limit)
                if(expected!=null&&declared>=0)check(expected==declared)
                var n=0L
                conn.inputStream.use{incoming->checkNotNull(c.contentResolver.openOutputStream(uri,"wt")).use{dest->
                    val buffer=ByteArray(65536)
                    while(true){WdPower.requireOn(c);val count=incoming.read(buffer);if(count<0)break;check(n<=limit-count&&count>0);dest.write(buffer,0,count);n+=count}
                }}
                if(declared>=0)check(n==declared)
                if(expected!=null)check(n==expected)
                WdPower.requireOn(c);n
            }
        }catch(e:TransportError){if(e.code==401||e.code==403)consoleSession=null;throw e}
        finally{WdPower.leave(conn);conn.disconnect()}
    }
    internal fun consoleVirtualFrame(c:Context,tick:Long,sequence:Long):android.graphics.Bitmap=synchronized(consoleLock){
        require(tick>=0&&sequence>=0)
        val conf=scoped(c,"events:read")
        val sess=consoleAuth(c,conf)
        val r=consoleHttp(c,conf,"/api/flip/virtual/frame?tick=$tick&sequence=$sequence","GET","__Host-wd-rust="+sess.cookie+"; __Host-wd-rust-form="+sess.form)
        require(r.contentType?.substringBefore(';') in listOf("image/png","image/jpeg","image/webp"))
        val opts=android.graphics.BitmapFactory.Options().apply{inJustDecodeBounds=true}
        android.graphics.BitmapFactory.decodeByteArray(r.bytes,0,r.bytes.size,opts)
        check(opts.outWidth in 1..4096&&opts.outHeight in 1..4096)
        opts.inJustDecodeBounds=false;opts.inSampleSize=if(maxOf(opts.outWidth,opts.outHeight)>1600)2 else 1
        checkNotNull(android.graphics.BitmapFactory.decodeByteArray(r.bytes,0,r.bytes.size,opts))
    }
    /** Admin notice to the already enrolled Flip2 itself. Inspect only matching ACK metadata; no other message output. */
    internal fun consoleNotice(c:Context,command:JSONObject):JSONObject=synchronized(consoleLock){
        val conf=scoped(c,"events:read")
        val device=conf.getString("device");require(device.matches(Regex("[a-f0-9]{32}")))
        val sess=consoleAuth(c,conf)
        val cookie="__Host-wd-rust="+sess.cookie+"; __Host-wd-rust-form="+sess.form
        val sid=command.getString("sid");val rev=command.getInt("rev");val op=command.getString("op")
        require(sid.matches(Regex("[a-f0-9]{32}"))&&rev in 1..10000&&op in listOf("begin","update","end","cancel","fail"))
        val issued=command.getLong("issued");val token="$sid.$rev";val id="wdnotice.$token"
        val body="WDN1 "+command.toString()
        require(body.toByteArray(Charsets.UTF_8).size<=16384)
        val payload=JSONObject().put("id",id).put("kind","text").put("body",body)
        val r=json(consoleHttp(c,conf,"/api/wd/v1/admin/devices/$device/events","POST",cookie,payload.toString().toByteArray(Charsets.UTF_8),"application/json",sess.form).bytes)
        check(r.optString("id")==id&&r.optString("source")=="big"&&r.optString("target")==device&&r.optString("body")==body)
        var after=r.optLong("seq",0);check(after>0)
        val deadline=android.os.SystemClock.elapsedRealtime()+20000
        while(android.os.SystemClock.elapsedRealtime()<deadline){
            WdPower.requireOn(c)
            val page=json(consoleHttp(c,conf,"/api/wd/v1/admin/events?after=$after&limit=50","GET",cookie).bytes)
            val rows=page.getJSONArray("events");require(rows.length()<=50)
            var last=after
            for(i in 0 until rows.length()){
                val x=rows.getJSONObject(i);val seq=x.getLong("seq");check(seq>last);last=seq
                if(x.optString("id")!="wdack.$token"||x.optString("source")!=device||x.optString("target")!="big"||x.optString("kind")!="text")continue
                val now=System.currentTimeMillis()/1000;val at=x.optLong("at",0)
                val raw=x.optString("body");if(!raw.startsWith("WDA1 "))continue
                val a=JSONObject(raw.removePrefix("WDA1 "));val ackAt=a.optLong("at",0)
                if(a.optString("token")!=token||a.optString("op")!=op||at !in (issued-3)..(now+3)||ackAt !in (issued-3)..(now+3)||now-issued>25||now-ackAt>20||a.opt("allowed") !is Boolean)continue
                val state=a.optString("status")
                require(state in listOf("posted","removed","ongoing","ongoing-denied","ongoing-ineligible","promoted","blocked","rejected","expired","unconfirmed"))
                val live=command.optString("kind") in listOf("live","qa")
                val ok=if(op in listOf("end","cancel","fail"))state=="removed" else if(live)state in listOf("promoted","ongoing","ongoing-denied","ongoing-ineligible") else state=="posted"
                return@synchronized JSONObject().put("ok",ok).put("status",state).put("allowed",a.getBoolean("allowed")).put("at",ackAt)
            }
            check(page.getLong("nextAfter")>=last)
            after=last
            if(rows.length()<50)Thread.sleep(650)
        }
        error("通知无有效设备回执；未重发")
    }
    private fun json(bytes:ByteArray)=JSONObject(bytes.toString(Charsets.UTF_8))
    private fun permits(conf:JSONObject,scope:String):Boolean {
        val scopes=conf.getJSONArray("scopes")
        return (0 until scopes.length()).any{scopes.optString(it)==scope}
    }
    private fun scoped(c:Context,scope:String):JSONObject {
        WdPower.requireOn(c)
        val conf=cfg(c)?:throw NotEnrolled()
        if(!permits(conf,scope))throw ScopeDenied()
        return conf
    }
    private fun request(c:Context,conf:JSONObject,req:JSONObject,raw:ByteArray?=null,download:Boolean=false,serverClock:((Long)->Unit)?=null,wakeGeneration:Long?=null)=
        guard.stage(LockStage.NETWORK){call(c,conf.getString("endpoint"),conf.getString("token"),req,raw,download,conf.optString("pin"),serverClock=serverClock,wakeGeneration=wakeGeneration)}
    private fun installationPrefs(c:Context)=c.getSharedPreferences("wd-installation",Context.MODE_PRIVATE)
    private fun installationId(c:Context):String {
        val prefs=installationPrefs(c)
        prefs.getString("device",null)?.takeIf{it.matches(Regex("[0-9a-f]{32}"))}?.let{return it}
        val old=cfg(c)?.optString("device")?.takeIf{it.matches(Regex("[0-9a-f]{32}"))}
        val id=old?:UUID.randomUUID().toString().replace("-","")
        check(prefs.edit().putString("device",id).trackedCommit())
        return id
    }

    private fun enrollmentProof(c:Context):String {
        require(c.packageName=="dev.watchingdot.wd_android.public")
        val store=installationPrefs(c)
        val purpose="rn-installation-proof-v1"
        val saved=store.getString(purpose,null)
        if(saved!=null)return Vault.open(saved,purpose).also { require(it.matches(Regex("[A-Za-z0-9_-]{43}"))) }
        val bytes=ByteArray(32).also{java.security.SecureRandom().nextBytes(it)}
        val proof=Base64.encodeToString(bytes,Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING)
        check(store.edit().putString(purpose,Vault.seal(proof,purpose)).trackedCommit())
        return proof
    }
    fun enrollmentInfo(c:Context):String=guard.enter(LockStage.OTHER){
        val proof=enrollmentProof(c)
        val hash=java.security.MessageDigest.getInstance("SHA-256").digest(proof.toByteArray(Charsets.UTF_8))
        JSONObject().put("device",installationId(c)).put("proofSha256",hash.joinToString(""){"%02x".format(it.toInt() and 255)}).toString()
    }
    fun login(c:Context, endpoint:String,pin:String):String=guard.enter(LockStage.OTHER){
        check(cfg(c)==null){"请先退出当前 WD 账号"}
        val url=base(WdMesh.endpoint(endpoint)).toString()
        val normalized=WdMesh.initialPin(url,pin)
        val id=installationId(c)
        val command=JSONObject().put("path","/api/wd/v1/device-connect").put("method","POST").put("body",JSONObject().put("device",id))
        check(c.packageName=="dev.watchingdot.wd_android.public")
        command.getJSONObject("body").put("enrollmentProof",enrollmentProof(c))
        val receipt=guard.stage(LockStage.NETWORK){json(call(c,url,null,command,pin=normalized))}
        require(receipt.optString("device")==id){"Registration receipt belongs to another installation"}
        val validated=WdBridge.core(WdBridge.command("pair_receipt").put("response",receipt).put("expectedDevice",id))
            .put("endpoint",url).put("pin",normalized)
        require(validated.optString("device")==id){"Invalid registration receipt identity"}
        // The password is absent from both the validated receipt and local preferences.
        (c.applicationContext as? WdApp)?.installDirect(null)
        check(prefs(c).edit().putString("pair",Vault.seal(validated.toString(),"pair")).trackedCommit())
        schedule(c)
        settings(c)
    }
    fun notify(c:Context,app:String,title:String,body:String,postedMs:Long,category:String,platformKey:String,removed:Boolean,sourceNotification:android.app.Notification?=null) {
        val wait=WdSyncDiag.now()
        WdSyncDiag.event("capture-wait")
        guard.enter(LockStage.CAPTURE) {
        WdSyncDiag.event("capture-acquired",WdSyncDiag.now()-wait)
        if(!WdNotificationAccess.mayDeliver(c) || !WdNotificationOwner.mayInspect(c.packageName,app,WdPower.enabled(c),WdNotificationAccess.enabledListeners(c)))return
        WdPower.requireOn(c)
        val conf=cfg(c)?:return
        if(!permits(conf,"notification:write"))return
        val device=conf.getString("device")
        val key=NativeCapture.hash(device,app,platformKey)
        val fingerprint=NativeCapture.hash(key,postedMs.toString(),title,body,category,removed.toString())
        val icon=NativeCapture.icon(c,app,sourceNotification)
        val accepted=Queue(c).use{q->q.capture(key,fingerprint,removed){revision,state->
            val id=UUID.nameUUIDFromBytes((key+":"+revision).toByteArray()).toString()
            val req=WdBridge.core(WdBridge.command("notification").put("id",id).put("app",app).put("body",NoticePayload.bounded(body.ifBlank{title})))
            val capture=JSONObject().put("key",key).put("version",revision).put("state",state)
            NativeCapture.appLabel(c,app,sourceNotification)?.let{capture.put("appLabel",it)}
            if(icon!=null){
                capture.put("appVersion",icon.first)
                capture.put("rgba32",icon.second)
            }
            if(postedMs>=1000)req.getJSONObject("body").put("title",title.take(1024)).put("publishedAt",postedMs/1000)
                .put("notificationType",category).put("capture",capture)
            id to req
        }}
        if(!accepted){prefs(c).edit().putBoolean("overflow",true).apply()}
        // Only an actual pending encrypted outbox needs urgent work.
        val pending=Queue(c).use{it.count()}
        WdSyncDiag.event("capture-queue",count=pending)
        val queued=pending>0
        if(queued)WdMessagingService.signal()
        schedule(c,urgent=queued)
    }}
    fun verifyReceipt(c:Context,raw:String,id:String,bytes:ByteArray?,expected:String)=guard.enter(LockStage.HISTORY){
        val r=JSONObject(raw)
        check(r.getString("source")==cfg(c)?.getString("device") && r.getString("target")=="big" && r.getLong("seq")>0 && r.getString("id")==id)
        if(bytes==null){check(r.getString("kind")=="text" && r.getString("body")==expected)}
        else {
            check(r.getString("kind")=="attachment")
            val f=r.getJSONObject("attachment")
            check(f.getString("name")==expected)
            WdBridge.core(WdBridge.command("verify_file").put("size",f.getLong("size")).put("sha256",f.getString("sha256")),bytes)
        }
        rememberSent(c,r,expected)
    }
    // Kept in wd-secure alongside incoming history, so unpair clears both.
    private fun sentHistory(p:android.content.SharedPreferences):JSONArray =
        p.getString("sent-history",null)?.let{JSONArray(Vault.open(it,"sent-history:v1"))}?:JSONArray()

    private fun rememberSent(c:Context,receipt:JSONObject,label:String):Boolean=try{
        val p=prefs(c)
        val rows=sentHistory(p)
        val seq=receipt.getLong("seq")
        val keep=(0 until rows.length()).map{rows.getJSONObject(it)}.filter{it.optLong("seq")!=seq}
        val clean=JSONArray(keep)
        val kind=receipt.getString("kind")
        val row=JSONObject().put("seq",seq).put("source",receipt.getString("source")).put("kind",kind)
        if(kind=="attachment")row.put("attachment",JSONObject().put("name",label.take(512)))
        else row.put("body",label)
        if(receipt.has("at"))row.put("at",receipt.getLong("at"))
        clean.put(row)
        p.edit().putString("sent-history",Vault.seal(clean.toString(),"sent-history:v1")).trackedCommit()
    }catch(_:Exception){false}

    fun conversation(c:Context):JSONArray=readConversation(c).rows

    fun readConversation(c:Context,recent:Int?=null,checkpoint:()->Unit={},cache:HistoryReadCache?=null,before:Long?=null):HistoryReadResult{
        val started=WdSyncDiag.now()
        val snapshot=guard.enter(LockStage.HISTORY){prefs(c).all}
        val decrypt=Vault.historyOpener()
        val open:(String,String)->String=cache?.reader(recent!=null,decrypt)?:decrypt
        if(recent==null)WdSyncDiag.event("conversation-full-start",count=snapshot.size)
        val rawPair=snapshot["pair"] as? String
        val store=if(recent==null&&rawPair!=null)WdHistoryCheckpointStore(c,HistoryCheckpointCodec.pairFingerprint(rawPair),
            current={prefs(c).getString("pair",null)==rawPair},decrypt=decrypt,encrypt=Vault::seal) else null
        val result=try{HistoryReader.read(snapshot,open,recent,checkpoint,store,before){done,total->
            if(recent==null)WdSyncDiag.event("conversation-full-progress",WdSyncDiag.now()-started,done,total)
        }}catch(e:kotlinx.coroutines.CancellationException){if(recent==null)WdSyncDiag.event("conversation-full-cancelled",WdSyncDiag.now()-started);throw e}
        finally{runCatching{store?.close()}}
        if(recent==null)WdSyncDiag.event("conversation-checkpoints",WdSyncDiag.now()-started,result.checkpointHits,result.checkpointWrites)
        WdSyncDiag.event(if(recent==null)"conversation-merged" else "conversation-recent",WdSyncDiag.now()-started,result.rows.length())
        if(result.errors>0)WdSyncDiag.event("conversation-partial",count=result.errors)
        return result
    }

    fun clearHistoryCheckpoints(c:Context)=WdHistoryCheckpointStore.clear(c)

    fun findAttachment(c:Context,seq:Long):JSONObject {
        val snapshot=guard.enter(LockStage.HISTORY){scoped(c,"file:read");prefs(c).all}
        return checkNotNull(HistoryReader.attachment(snapshot,seq,Vault::open))
    }

    fun findAttachmentById(c:Context,id:String):JSONObject {
        val snapshot=guard.enter(LockStage.HISTORY){scoped(c,"file:read");prefs(c).all}
        return checkNotNull(HistoryReader.attachmentById(snapshot,id,Vault::open))
    }

    internal fun mergeConversation(snapshot:Map<String,*>,open:(String,String)->String):JSONArray =
        HistoryReader.read(snapshot,open).rows

    fun awaitChange(c:Context,generation:Long) {
        val (conf,after)=guard.enter(LockStage.OTHER){
            if(Queue(c).use{it.page().isNotEmpty()} && cfg(c)?.let{permits(it,"notification:write")}==true)return
            val enc=prefs(c).getString("history",null)
            scoped(c,"events:read") to (enc?.let{JSONObject(Vault.open(it,"history")).getLong("cursor")}?:0L)
        }
        request(c,conf,JSONObject().put("method","GET").put("path","/api/wd/v1/device/wake?after=$after"),wakeGeneration=generation)
    }
    internal fun clipboardPeer(c:Context):Pair<String,String>{
        val conf=scoped(c,"events:read")
        return conf.getString("device") to conf.getString("endpoint")
    }
    internal fun clipboardHttp(c:Context,peer:Pair<String,String>,req:JSONObject):ByteArray {
        val conf=scoped(c,"events:read")
        check((conf.getString("device") to conf.getString("endpoint"))==peer)
        check(req.getString("path").startsWith("/api/wd/v1/device/clipboard-"))
        return call(c,peer.second,conf.getString("token"),req,pin=conf.optString("pin"),maxResponse=13_340_000)
    }
    // The WD bearer stays on the pinned WD HTTPS route; LAN never receives it.
    private fun directConfig(c:Context,scope:String="events:read"):JSONObject {
        check(directFixtureEnabled)
        val conf=scoped(c,scope)
        require(conf.optString("pin").isNotBlank())
        check(permits(conf,"file:read")||permits(conf,"file:write"))
        return conf
    }
    fun directHost(c:Context):JSONObject=guard.enter(LockStage.OTHER){
        val conf=directConfig(c)
        val req=JSONObject().put("path","/api/wd/v1/device/direct-host").put("method","GET")
        json(request(c,conf,req)).also{check(it.getString("device")==conf.getString("device"))}
    }
    fun directRegistration(c:Context,certificate:String,binding:String,session:String,revokeNonce:String?=null):JSONObject=guard.enter(LockStage.OTHER){
        val conf=directConfig(c)
        val body=JSONObject().put("certificate",certificate).put("binding",binding).put("session",session)
        if(revokeNonce!=null)body.put("revoke",true).put("nonce",revokeNonce)
        val req=JSONObject().put("path","/api/wd/v1/device/direct-key").put("method","POST").put("body",body)
        val reply=json(request(c,conf,req))
        check(reply.getString("device")==conf.getString("device") && reply.getString("binding")==binding)
        reply
    }
    fun directRequests(c:Context,intent:JSONObject?=null):JSONObject=guard.enter(LockStage.OTHER){
        val scope=when{intent==null->"events:read";intent.getBoolean("upload")->"file:write";else->"file:read"}
        val query=JSONObject().put("path","/api/wd/v1/device/direct").put("method",if(intent==null)"GET" else "POST")
        if(intent!=null)query.put("body",intent)
        json(request(c,directConfig(c,scope),query))
    }
    fun pullOnly(c:Context)=guard.enter(LockStage.HISTORY){refresh(c,scoped(c,"events:read"),false)}
    fun schedule(c:Context,urgent:Boolean=false) {
        if(!WdNotificationAccess.mayDeliver(c)||!prefs(c).contains("pair"))return
        val service=ComponentName(c,WdJobService::class.java)
        val scheduler=c.getSystemService(JobScheduler::class.java)
        val retryAt=prefs(c).getLong(Delivery.RETRY_KEY,0)
        if(Build.VERSION.SDK_INT>=31 && WdUrgencyPolicy.mayExpedite(Build.VERSION.SDK_INT,WdMessagingService.running,urgent,
            WdNotificationAccess.mayDeliver(c),retryAt,System.currentTimeMillis(),scheduler.getPendingJob(1706)!=null)){
            // The OS may deny expedited quota. Keep the ordinary durable job as fallback.
            runCatching { scheduler.schedule(JobInfo.Builder(1706,service).setExpedited(true)
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).build()) }
        }
        if(scheduler.getPendingJob(1704)==null)scheduler.schedule(JobInfo.Builder(1704,service)
            .setMinimumLatency((prefs(c).getLong(Delivery.RETRY_KEY,0)-System.currentTimeMillis()).coerceAtLeast(0))
            .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).setBackoffCriteria(30_000,JobInfo.BACKOFF_POLICY_EXPONENTIAL).build())
        if(scheduler.getPendingJob(1705)==null)scheduler.schedule(JobInfo.Builder(1705,service)
            .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).setPeriodic(15*60*1000).setPersisted(true).build())
    }
    fun sync(c:Context,cap:Int=40,realtime:Boolean=false,continueWork:()->Boolean={true}):Boolean {
        val mode=if(realtime)"foreground" else "background"
        val waiting=WdSyncDiag.now()
        WdSyncDiag.event("$mode-wait")
        return guard.enter(LockStage.CAPTURE,realtime){
        WdSyncDiag.event("$mode-acquired",WdSyncDiag.now()-waiting)
        if(!continueWork() || !WdNotificationAccess.mayDeliver(c))return@enter false
        val conf=cfg(c)?:return@enter false
        // Drain inbound commands before each bounded foreground upload batch.
        if(realtime && permits(conf,"events:read"))guard.stage(LockStage.HISTORY){refresh(c,conf,continueWork=continueWork)}
        var uploaded=0
        if(permits(conf,"notification:write"))Queue(c).use{q->
            uploaded=Delivery.consumeWhile(q.page().take(cap),continueWork) { (id,sealed) ->
                val req=JSONObject(Vault.open(sealed,"outbox:$id"))
                val event=req.getJSONObject("body")
                val data=event.optJSONObject("capture")
                val cacheName="source-icon:"+conf.getString("device")+":"+event.optString("app")+":"+data?.optLong("appVersion",-1)
                val reuse=data?.has("rgba32")==true && prefs(c).contains(cacheName)
                val wire=if(reuse)JSONObject(req.toString()).also{it.getJSONObject("body").getJSONObject("capture").remove("rgba32")} else req
                val receipt=try {
                    try { json(request(c,conf,wire)) } catch(missing:TransportError){
                        if(!reuse || missing.code!=409)throw missing
                        json(request(c,conf,req))
                    }
                } catch(e:TransportError){
                    // Pre-metadata servers deny unknown JSON fields. Never retry ambiguous I/O
                    // errors with another body. Preserve ID and retain the encrypted queue until ACK.
                    if(e.code!=400)throw e
                    val v32=JSONObject(req.toString())
                    v32.getJSONObject("body").remove("capture")
                    try { json(request(c,conf,v32)) } catch(old:TransportError) {
                        if(old.code!=400)throw old
                        json(request(c,conf,NoticePayload.legacy(v32)?:throw old))
                    }
                }
                check(receipt.optString("id")==id&&receipt.optString("source")==conf.getString("device")
                    &&receipt.optString("target")=="big"&&receipt.optString("kind")=="notification"&&receipt.optLong("seq")>0){"未收到可验证回执"}
                val body=req.getJSONObject("body")
                body.optJSONObject("capture")?.let{cap->
                    val name="capture:"+conf.getString("device")+":"+receipt.getLong("seq")
                    val update=prefs(c).edit()
                    val iconKey="source-icon:"+conf.getString("device")+":"+body.getString("app")+":"+cap.optLong("appVersion",-1)
                    if(cap.has("rgba32"))update.putString(iconKey,Vault.seal(cap.remove("rgba32").toString(),iconKey))
                    val details=JSONObject().put("capture",cap).put("title",body.optString("title")).put("notificationType",body.optString("notificationType")).put("publishedAt",body.optLong("publishedAt"))
                    check(update.putString(name,Vault.seal(details.toString(),name)).trackedCommit())
                }
                guard.stage(LockStage.COMMIT){q.ack(id)}
            }
        }
        WdSyncDiag.event("$mode-batch",count=uploaded)
        if(permits(conf,"notification:write"))WdSyncDiag.event("$mode-pending",count=Queue(c).use{it.count()})
        if(!continueWork()){WdSyncDiag.event("$mode-yield",count=uploaded);return@enter false}
        if(permits(conf,"notification:write") && Queue(c).use{it.page().isNotEmpty()})return@enter true
        if(!realtime && permits(conf,"events:read")) guard.stage(LockStage.HISTORY){refresh(c,conf,continueWork=continueWork)}
        false
    }}
    private fun refresh(c:Context,conf:JSONObject,alert:Boolean=true,continueWork:()->Boolean={true}) {
        if(!continueWork())return
        WdSyncDiag.event("refresh-start")
        val p=prefs(c)
        val saved=p.getString("history",null)?.let{JSONObject(Vault.open(it,"history"))}?:JSONObject()
        val after=saved.optLong("cursor")
        val req=WdBridge.core(WdBridge.command("events").put("after",after))
        val started=android.os.SystemClock.elapsedRealtime()
        var clock:NoticePageTime?=null
        val raw=json(request(c,conf,req,serverClock={date ->
            clock=NoticePageTime.from(date,started,android.os.SystemClock.elapsedRealtime())
        }))
        val received=android.os.SystemClock.elapsedRealtime()
        val verified=WdBridge.core(WdBridge.command("page_receipt").put("after",after).put("device",conf.getString("device")).put("response",raw))
        val list=saved.optJSONArray("events")?:JSONArray()
        val incoming=verified.getJSONArray("events")
        WdSyncDiag.event("refresh-page",received-started,incoming.length())
        val device=conf.getString("device")
        for(i in 0 until incoming.length()){
            // Confirmed ACKs are journaled by sequence. If interrupted before cursor commit,
            // the next owner replays the same page but skips already confirmed commands.
            if(!continueWork()){WdSyncDiag.event("refresh-yield",count=i);return}
            val event=incoming.getJSONObject(i)
            if(!event.optString("id").startsWith("wdnotice.") || event.optString("source")!="big")continue
            val pageTime=checkNotNull(clock)
            val (nowForExpiry,nowForFuture)=pageTime.bounds()
            val cmd=runCatching { NoticeCommand.parse(event,device,nowForExpiry,WdNotices.templates(c),allowExpired=true,futureNow=nowForFuture) }.getOrNull()?:continue
            if(!permits(conf,"message:write"))continue
            val seq=event.getLong("seq")
            val id="wdack."+cmd.token
            try {
                AckJournal(p).deliver(device,seq,id,{body->JSONObject(text(c,body,id))}) {
                val publishing=android.os.SystemClock.elapsedRealtime()
                val now=pageTime.now()
                val status=when {
                    cmd.issued<now-25 || event.getLong("at")<now-25 -> "expired"
                    seq<=p.getLong("wd-seen-"+device,0L) -> "rejected"
                    else -> runCatching { WdNotices.apply(c,cmd,device,pageTime::now) }.getOrDefault("rejected")
                }
                val confirmed=android.os.SystemClock.elapsedRealtime()
                val ack="WDA1 "+JSONObject().put("token",cmd.token).put("op",cmd.op).put("status",status)
                    .put("fetchMs",received-started).put("queueMs",publishing-received)
                    .put("applyMs",confirmed-publishing).put("eventSeq",seq)
                    .put("at",pageTime.now()).put("allowed",WdNotices.allowed(c)).toString()
                ack
                }
            }catch(e:Exception){
                if(cmd.spec.kind=="live")WdNotices.stopPull(device,cmd.sid)
                throw e
            }
        }
        if(!continueWork()){WdSyncDiag.event("refresh-yield",count=incoming.length());return}
        // A verified empty unchanged page still records availability, but does not
        // rewrite identical encrypted history with a new nonce every 8 seconds.
        if(incoming.length()==0 && saved.has("cursor") && verified.getLong("nextAfter")==after){
            check(p.edit().putLong("lastSyncAt",System.currentTimeMillis()).trackedCommit())
            WdSyncDiag.event("refresh-committed",WdSyncDiag.now()-started,0)
            return
        }
        val combined=JSONArray()
        val count=list.length()+incoming.length()
        val edit=p.edit()
        // Archive full pages with the cursor in the same encrypted preference transaction.
        if (count > 200) {
            val name="inbox-page:"+list.getJSONObject(0).getLong("seq")
            edit.putString(name,Vault.seal(list.toString(),name))
        } else for(i in 0 until list.length()) combined.put(list.getJSONObject(i))
        for(i in 0 until incoming.length()) combined.put(incoming.getJSONObject(i))
        check(edit.putString("history",Vault.seal(JSONObject().put("cursor",verified.getLong("nextAfter")).put("events",combined).toString(),"history")).putLong("lastSyncAt",System.currentTimeMillis()).trackedCommit())
        WdSyncDiag.event("refresh-committed",WdSyncDiag.now()-started,incoming.length())
        if(alert && saved.has("cursor"))postIncoming(c,incoming)
    }

    fun postIncoming(c:Context,rows:JSONArray) {
        if(!WdPower.enabled(c))return
        if(Build.VERSION.SDK_INT>=33 && c.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)!=android.content.pm.PackageManager.PERMISSION_GRANTED)return
        val manager=c.getSystemService(android.app.NotificationManager::class.java)
        if(!manager.areNotificationsEnabled())return
        for(i in 0 until rows.length()){
            WdPower.requireOn(c)
            val e=rows.getJSONObject(i)
            if(e.optString("source")!="big" || e.optString("id").startsWith("wdnotice."))continue
            val line=if(e.optString("kind")=="attachment")"收到附件" else e.optString("body").take(160)
            WdNotices.inbox(c,e.getLong("seq"),line)
        }
    }

    fun arm(c:Context,task:String):String {
        val conf=scoped(c,"events:read")
        require(permits(conf,"message:write"))
        val app=c.applicationContext
        val device=conf.getString("device")
        val ticket=WdPower.ticket(app)
        WdPower.requireCurrent(app,ticket)
        val sid=WdNotices.authorize(device,task)
        // Only a local, explicit, single-session approval starts this short pull loop.
        // Never wake the screen, hold a wake lock or change a JobScheduler constraint.
        kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.IO).launch {
            while(!WdMessagingService.running && WdNotices.needsPull(device,sid)){
                try {
                    WdPower.during(app,ticket){
                        guard.enter(LockStage.HISTORY){
                            if(!WdNotices.needsPull(device,sid))return@enter
                            val paired=scoped(app,"events:read")
                            check(paired.getString("device")==device && permits(paired,"message:write"))
                            refresh(app,paired)
                        }
                    }
                }catch(_:Exception){
                    WdNotices.stopPull(device,sid)
                    break
                }
                kotlinx.coroutines.delay(750)
            }
        }
        return sid
    }

    fun history(c:Context):String=prefs(c).getString("history",null)?.let{JSONObject(Vault.open(it,"history")).getJSONArray("events").toString()}?:"[]"
    fun policy(c:Context):String=guard.enter(LockStage.OTHER){val conf=scoped(c,"events:read");json(request(c,conf,WdBridge.core(WdBridge.command("policy")))).toString()}
    fun setPolicy(c:Context,rev:Long,hidden:List<String>):String=guard.enter(LockStage.OTHER){
        val conf=scoped(c,"filter:write");json(request(c,conf,WdBridge.core(WdBridge.command("set_policy").put("rev",rev).put("hidden",JSONArray(hidden))))).toString()
    }
    fun text(c:Context,body:String,id:String):String=guard.enter(LockStage.OTHER){
        val conf=scoped(c,"message:write")
        json(request(c,conf,WdBridge.core(WdBridge.command("text").put("id",id).put("body",body)))).toString()
    }
    fun upload(c:Context,name:String,b:ByteArray,id:String):String=guard.enter(LockStage.OTHER){
        val conf=scoped(c,"file:write")
        json(request(c,conf,WdBridge.core(WdBridge.command("upload").put("name",name).put("id",id),b),b)).toString()
    }
    fun download(c:Context,file:String,size:Long,hash:String):ByteArray=guard.enter(LockStage.OTHER){
        val conf=scoped(c,"file:read")
        val bytes=request(c,conf,WdBridge.core(WdBridge.command("download").put("file_id",file)),download=true)
        WdBridge.core(WdBridge.command("verify_file").put("size",size).put("sha256",hash),bytes)
        bytes
    }
}
class WdJobService: JobService() {
    companion object { private val lane=WdBackgroundLane() }
    private val active=java.util.concurrent.ConcurrentHashMap<Int,JobParameters>()
    override fun onStartJob(params:JobParameters):Boolean {
        if(!WdNotificationAccess.mayDeliver(this))return false
        if(WdMessagingService.running){WdMessagingService.signal();return false}
        val ticket=WdPower.ticket(this)
        active[params.jobId]=params
        Thread{
            val mayContinue={lane.mayContinue(active[params.jobId] === params,WdMessagingService.running)}
            // A competing regular job requests normal retry, not a second drainer.
            val retry=if(!lane.acquire()) true else try{
                WdPower.during(this,ticket){
                    Delivery.drain(mayContinue) {
                        WdPower.requireCurrent(this,ticket)
                        // Bound lock hold; recheck inside sync before every next HTTP request.
                        WdClient.sync(this,4,continueWork=mayContinue)
                    }
                    if(WdMessagingService.running)WdMessagingService.signal()
                    false
                }
            }
                catch(_:WdPower.Disabled){false}
                catch(e:WdClient.TransportError){Delivery.transient(e.code)}
                catch(_:Exception){true}
            finally{lane.release()}
            if(active.remove(params.jobId,params))jobFinished(params,retry&&params.jobId==1704&&WdPower.enabled(this))
        }.start()
        return true
    }
    override fun onStopJob(params:JobParameters):Boolean {
        active.remove(params.jobId,params)
        return WdNotificationAccess.mayDeliver(this)&&params.jobId==1704
    }
}

