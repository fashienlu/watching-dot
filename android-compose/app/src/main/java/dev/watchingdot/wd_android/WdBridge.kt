package dev.watchingdot.wd_android
import com.watchingdotmobile.MainActivity
import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.app.job.JobService
import android.app.job.JobParameters
import android.content.ComponentName
import android.content.Context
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
    fun open(text:String,purpose:String):String {
        val b=Base64.decode(text,Base64.NO_WRAP)
        check(b.size>28)
        return Cipher.getInstance("AES/GCM/NoPadding").run{
            init(Cipher.DECRYPT_MODE,key(),GCMParameterSpec(128,b.copyOfRange(0,12)));updateAAD(purpose.toByteArray());doFinal(b.copyOfRange(12,b.size)).toString(Charsets.UTF_8)
        }
    }
}
internal class Queue(c:Context):SQLiteOpenHelper(c,"wd-outbox.db",null,1) {
    override fun onCreate(db:SQLiteDatabase){db.execSQL("CREATE TABLE outbox(id TEXT PRIMARY KEY, payload TEXT NOT NULL)")}
    override fun onUpgrade(db:SQLiteDatabase,old:Int,new:Int){error("migration required")}
    fun append(id:String, payload:JSONObject):Boolean {
        val db=writableDatabase
        db.beginTransaction()
        try {
            if(db.rawQuery("SELECT count(*) FROM outbox",null).use{it.moveToFirst();it.getInt(0)}>=512)return false
            db.execSQL("INSERT INTO outbox VALUES(?,?)",arrayOf(id,Vault.seal(payload.toString(),"outbox:$id")))
            db.setTransactionSuccessful()
            return true
        } finally { db.endTransaction() }
    }
    fun page():List<Pair<String,String>> = readableDatabase.rawQuery("SELECT id,payload FROM outbox ORDER BY rowid LIMIT 40",null).use{
        val list=mutableListOf<Pair<String,String>>()
        while(it.moveToNext())list.add(it.getString(0) to it.getString(1));list
    }
    fun ack(id:String){ writableDatabase.delete("outbox","id=?",arrayOf(id)) }

}
internal object WdClient {
    private val lock=Any()
    private fun prefs(c:Context)=c.getSharedPreferences("wd-secure",Context.MODE_PRIVATE)
    private fun cfg(c:Context):JSONObject?=prefs(c).getString("pair",null)?.let{JSONObject(Vault.open(it,"pair"))}
    fun settings(c:Context):String {
        val conf=cfg(c)
        return JSONObject().put("paired",conf!=null).put("configured",conf?.optString("endpoint")?:"").put("overflow",prefs(c).getBoolean("overflow",false))
            .put("lastSyncAt",prefs(c).getLong("lastSyncAt",0L)).put("defaultEndpoint",WdMesh.DEFAULT_ENDPOINT).put("scopes",conf?.optJSONArray("scopes")?:JSONArray()).toString()
    }
    private fun base(text:String):URI {
        val u=URI(text.trim())
        val address=u.host?:error("请输入 Big 私网 HTTPS 地址")
        require(u.scheme=="https"&&u.rawUserInfo==null&&u.rawQuery==null&&u.rawFragment==null&&(u.rawPath.isNullOrEmpty()||u.rawPath=="/")){"请输入 Big 私网 HTTPS 地址"}
        val octets=address.split('.').mapNotNull{it.toIntOrNull()}
        val private=octets.size==4&&octets.all{it in 0..255}&&(octets[0]==10||(octets[0]==192&&octets[1]==168)||(octets[0]==172&&octets[1] in 16..31)||(octets[0]==100&&octets[1] in 64..127))
        require(private&&u.port in -1..65535){"只允许 Big 私网地址"}
        return URI("https",null,address,u.port,null,null,null)
    }
    fun readBounded(input:InputStream,max:Int):ByteArray=input.use{
        val out=java.io.ByteArrayOutputStream()
        val buf=ByteArray(8192)
        while(true){val n=it.read(buf);if(n<0)break;if(out.size()+n>max)error("内容超出大小限制");out.write(buf,0,n)}
        out.toByteArray()
    }
    internal class TransportError(val code:Int, val retryAt:Long = 0L):Exception("HTTP $code")
    internal class NotEnrolled:IllegalStateException()
    internal class ScopeDenied:IllegalStateException()

    private fun call(c:Context,base:String,authorization:String?,request:JSONObject,raw:ByteArray?=null,download:Boolean=false,pin:String="",maxResponse:Int=if(download)WdAttachmentRead.MAX_V1_BYTES else 2_000_000):ByteArray {
        Delivery.checkAllowed(prefs(c), System.currentTimeMillis())
        val path=request.getString("path")
        require(path.startsWith("/api/wd/v1/"))
        val conn=base(base).resolve(path).toURL().openConnection(java.net.Proxy.NO_PROXY) as HttpsURLConnection
        try {
            WdPower.enter(c,conn)
            // A pin substitutes only for CA-chain trust. Keep platform hostname verification.
            if(pin.isNotEmpty())conn.sslSocketFactory=WdTls.socketFactory(pin)
            conn.instanceFollowRedirects=false
            conn.connectTimeout=5000
            conn.readTimeout=6000
            conn.requestMethod=request.getString("method")
            conn.setRequestProperty("Accept",if(download)"application/octet-stream" else "application/json")
            authorization?.let{conn.setRequestProperty("Authorization","Bearer $it")}
            val data=raw?:request.optJSONObject("body")?.toString()?.toByteArray(Charsets.UTF_8)
            if(data!=null) {
                conn.setRequestProperty("Content-Type",if(raw!=null)"application/octet-stream" else "application/json")
                if(raw!=null)conn.setRequestProperty("X-WD-File-Meta",request.getString("fileMeta"))
                conn.doOutput=true;conn.setFixedLengthStreamingMode(data.size);conn.outputStream.use{it.write(data)}
            }
            val status=conn.responseCode
            Delivery.rememberLimit(prefs(c), status, conn.getHeaderField("Retry-After"), System.currentTimeMillis())
            WdPower.requireOn(c)
            if(status !in 200..299)throw TransportError(status, prefs(c).getLong(Delivery.RETRY_KEY, 0L))

            if(status==204)return ByteArray(0)
            if(download)check(conn.contentType?.substringBefore(';')=="application/octet-stream"){"服务器未返回附件"}
            return readBounded(conn.inputStream,maxResponse).also { WdPower.requireOn(c) }
        } finally{WdPower.leave(conn);conn.disconnect()}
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
    private fun request(c:Context,conf:JSONObject,req:JSONObject,raw:ByteArray?=null,download:Boolean=false)=
        call(c,conf.getString("endpoint"),conf.getString("token"),req,raw,download,conf.optString("pin"))
    private fun installationPrefs(c:Context)=c.getSharedPreferences("wd-installation",Context.MODE_PRIVATE)
    private fun installationId(c:Context):String {
        val prefs=installationPrefs(c)
        prefs.getString("device",null)?.takeIf{it.matches(Regex("[0-9a-f]{32}"))}?.let{return it}
        val old=cfg(c)?.optString("device")?.takeIf{it.matches(Regex("[0-9a-f]{32}"))}
        val id=old?:UUID.randomUUID().toString().replace("-","")
        check(prefs.edit().putString("device",id).commit())
        return id
    }

    private fun enrollmentProof(c:Context):String {
        require(c.packageName=="dev.watchingdot.wd_android.react")
        val store=installationPrefs(c)
        val purpose="rn-installation-proof-v1"
        val saved=store.getString(purpose,null)
        if(saved!=null)return Vault.open(saved,purpose).also { require(it.matches(Regex("[A-Za-z0-9_-]{43}"))) }
        val bytes=ByteArray(32).also{java.security.SecureRandom().nextBytes(it)}
        val proof=Base64.encodeToString(bytes,Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING)
        check(store.edit().putString(purpose,Vault.seal(proof,purpose)).commit())
        return proof
    }
    fun enrollmentInfo(c:Context):String=synchronized(lock){
        val proof=enrollmentProof(c)
        val hash=java.security.MessageDigest.getInstance("SHA-256").digest(proof.toByteArray(Charsets.UTF_8))
        JSONObject().put("device",installationId(c)).put("proofSha256",hash.joinToString(""){"%02x".format(it.toInt() and 255)}).toString()
    }
    fun login(c:Context, endpoint:String,pin:String):String=synchronized(lock){
        check(cfg(c)==null){"请先退出当前 WD 账号"}
        val url=base(WdMesh.endpoint(endpoint)).toString()
        val normalized=WdMesh.initialPin(url,pin)
        val id=installationId(c)
        val command=JSONObject().put("path","/api/wd/v1/device-connect").put("method","POST").put("body",JSONObject().put("device",id))
        if(c.packageName=="dev.watchingdot.wd_android.react"){
            require(url==WdMesh.DEFAULT_ENDPOINT && normalized==WdMesh.initialPin(url,""))
            command.getJSONObject("body").put("enrollmentProof",enrollmentProof(c))
        }
        val receipt=json(call(c,url,null,command,pin=normalized))
        val validated=WdBridge.core(WdBridge.command("pair_receipt").put("response",receipt).put("expectedDevice",id))
            .put("endpoint",url).put("pin",normalized)
        // The password is absent from both the validated receipt and local preferences.
        check(prefs(c).edit().putString("pair",Vault.seal(validated.toString(),"pair")).commit())
        schedule(c)
        settings(c)
    }
    fun notify(c:Context,app:String,title:String,body:String) { synchronized(lock) {
        if(!WdNotificationAccess.mayDeliver(c) || !WdNotificationOwner.mayInspect(c.packageName,app,WdPower.enabled(c),WdNotificationAccess.enabledListeners(c)))return
        WdPower.requireOn(c)
        val conf=cfg(c)?:return
        if(!permits(conf,"notification:write"))return
        val id=UUID.randomUUID().toString()
        val req=WdBridge.core(WdBridge.command("notification").put("id",id).put("app",app).put("body",sequenceOf(title,body).filter{it.isNotBlank()}.joinToString("\n").take(16384)))
        if(!Queue(c).use{it.append(id,req)}){prefs(c).edit().putBoolean("overflow",true).apply()}
        schedule(c)
    }}
    fun verifyReceipt(c:Context,raw:String,id:String,bytes:ByteArray?,expected:String)=synchronized(lock){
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
        val keep=(0 until rows.length()).map{rows.getJSONObject(it)}.filter{it.optLong("seq")!=seq}.takeLast(99)
        val clean=JSONArray(keep)
        val kind=receipt.getString("kind")
        val row=JSONObject().put("seq",seq).put("source",receipt.getString("source")).put("kind",kind)
        if(kind=="attachment")row.put("attachment",JSONObject().put("name",label.take(512)))
        else row.put("body",label.take(512))
        clean.put(row)
        p.edit().putString("sent-history",Vault.seal(clean.toString(),"sent-history:v1")).commit()
    }catch(_:Exception){false}

    fun conversation(c:Context):JSONArray=synchronized(lock){
        val p=prefs(c)
        val inbox=JSONArray(history(c))
        val outbox=runCatching{sentHistory(p)}.getOrElse{JSONArray()}
        val bySeq=sortedMapOf<Long,JSONObject>()
        for(group in listOf(outbox,inbox)){
            for(i in 0 until group.length()){
                val row=group.optJSONObject(i)?:continue
                val seq=row.optLong("seq",0L)
                if(seq>0)bySeq[seq]=row
            }
        }
        JSONArray(bySeq.values.toList().takeLast(100))
    }
    fun pullOnly(c:Context)=synchronized(lock){refresh(c,scoped(c,"events:read"),false)}
    fun schedule(c:Context) {
        if(!WdNotificationAccess.mayDeliver(c)||!prefs(c).contains("pair"))return
        val service=ComponentName(c,WdJobService::class.java)
        val scheduler=c.getSystemService(JobScheduler::class.java)
        if(scheduler.getPendingJob(1704)==null)scheduler.schedule(JobInfo.Builder(1704,service)
            .setMinimumLatency((prefs(c).getLong(Delivery.RETRY_KEY,0)-System.currentTimeMillis()).coerceAtLeast(0))
            .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).setBackoffCriteria(30_000,JobInfo.BACKOFF_POLICY_EXPONENTIAL).build())
        if(scheduler.getPendingJob(1705)==null)scheduler.schedule(JobInfo.Builder(1705,service)
            .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).setPeriodic(15*60*1000).setPersisted(true).build())
    }
    fun sync(c:Context,cap:Int=40):Boolean=synchronized(lock){
        if(!WdNotificationAccess.mayDeliver(c))return@synchronized false
        val conf=cfg(c)?:return@synchronized false
        if(permits(conf,"notification:write"))Queue(c).use{q->
            for ((id,sealed) in q.page().take(cap)) {
                val req=JSONObject(Vault.open(sealed,"outbox:$id"))
                val receipt=json(request(c,conf,req))
                check(receipt.optString("id")==id&&receipt.optString("source")==conf.getString("device")
                    &&receipt.optString("target")=="big"&&receipt.optString("kind")=="notification"&&receipt.optLong("seq")>0){"未收到可验证回执"}
                q.ack(id)
            }
        }
        if(permits(conf,"notification:write") && Queue(c).use{it.page().isNotEmpty()})return@synchronized true
        if(permits(conf,"events:read")) refresh(c,conf)
        false
    }
    private fun refresh(c:Context,conf:JSONObject,alert:Boolean=true) {
        val p=prefs(c)
        val saved=p.getString("history",null)?.let{JSONObject(Vault.open(it,"history"))}?:JSONObject()
        val after=saved.optLong("cursor")
        val req=WdBridge.core(WdBridge.command("events").put("after",after))
        val raw=json(request(c,conf,req))
        val verified=WdBridge.core(WdBridge.command("page_receipt").put("after",after).put("device",conf.getString("device")).put("response",raw))
        val list=saved.optJSONArray("events")?:JSONArray()
        val incoming=verified.getJSONArray("events")
        val combined=JSONArray()
        val count=list.length()+incoming.length()
        for (i in (count-200).coerceAtLeast(0) until count)combined.put(if(i<list.length()) list.get(i) else incoming.get(i-list.length()))
        check(p.edit().putString("history",Vault.seal(JSONObject().put("cursor",verified.getLong("nextAfter")).put("events",combined).toString(),"history")).putLong("lastSyncAt",System.currentTimeMillis()).commit())
        if(alert && saved.has("cursor"))postIncoming(c,incoming)
    }

    fun postIncoming(c:Context,rows:JSONArray) {
        if(!WdPower.enabled(c))return
        if(Build.VERSION.SDK_INT>=33 && c.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)!=android.content.pm.PackageManager.PERMISSION_GRANTED)return
        val manager=c.getSystemService(android.app.NotificationManager::class.java)
        if(!manager.areNotificationsEnabled())return
        val channelId="wd.big.inbox"
        if(Build.VERSION.SDK_INT>=26)manager.createNotificationChannel(android.app.NotificationChannel(channelId,"Big 消息",android.app.NotificationManager.IMPORTANCE_DEFAULT))
        val open=android.app.PendingIntent.getActivity(c,0,android.content.Intent(c,MainActivity::class.java),android.app.PendingIntent.FLAG_IMMUTABLE)
        for(i in 0 until rows.length()){
            WdPower.requireOn(c)
            val e=rows.getJSONObject(i)
            if(e.optString("source")!="big")continue
            val line=if(e.optString("kind")=="attachment")"收到附件" else e.optString("body").take(160)
            val b=if(Build.VERSION.SDK_INT>=26)android.app.Notification.Builder(c,channelId)else android.app.Notification.Builder(c)
            val notification=b.setSmallIcon(android.R.drawable.stat_notify_chat).setContentTitle("Watching Dot · Big").setContentText(line)
                .setVisibility(android.app.Notification.VISIBILITY_PRIVATE).setOnlyAlertOnce(true).setAutoCancel(true).setContentIntent(open).build()
            manager.notify("wd.big.inbox."+e.getLong("seq"),1,notification)
        }
    }

    fun history(c:Context):String=prefs(c).getString("history",null)?.let{JSONObject(Vault.open(it,"history")).getJSONArray("events").toString()}?:"[]"
    fun policy(c:Context):String=synchronized(lock){val conf=scoped(c,"events:read");json(request(c,conf,WdBridge.core(WdBridge.command("policy")))).toString()}
    fun setPolicy(c:Context,rev:Long,hidden:List<String>):String=synchronized(lock){
        val conf=scoped(c,"filter:write");json(request(c,conf,WdBridge.core(WdBridge.command("set_policy").put("rev",rev).put("hidden",JSONArray(hidden))))).toString()
    }
    fun text(c:Context,body:String,id:String):String=synchronized(lock){
        val conf=scoped(c,"message:write")
        json(request(c,conf,WdBridge.core(WdBridge.command("text").put("id",id).put("body",body)))).toString()
    }
    fun upload(c:Context,name:String,b:ByteArray,id:String):String=synchronized(lock){
        val conf=scoped(c,"file:write")
        json(request(c,conf,WdBridge.core(WdBridge.command("upload").put("name",name).put("id",id),b),b)).toString()
    }
    fun download(c:Context,file:String,size:Long,hash:String):ByteArray=synchronized(lock){
        val conf=scoped(c,"file:read")
        val bytes=request(c,conf,WdBridge.core(WdBridge.command("download").put("file_id",file)),download=true)
        WdBridge.core(WdBridge.command("verify_file").put("size",size).put("sha256",hash),bytes)
        bytes
    }
}
class WdJobService: JobService() {
    private val active=java.util.concurrent.ConcurrentHashMap<Int,JobParameters>()
    override fun onStartJob(params:JobParameters):Boolean {
        if(!WdNotificationAccess.mayDeliver(this))return false
        val ticket=WdPower.ticket(this)
        active[params.jobId]=params
        Thread{
            val retry=try{
                WdPower.during(this,ticket){
                    Delivery.drain({ active[params.jobId] === params }) {
                        WdPower.requireCurrent(this,ticket)
                        WdClient.sync(this,12)
                    }
                    false
                }
            }
                catch(_:WdPower.Disabled){false}
                catch(e:WdClient.TransportError){Delivery.transient(e.code)}
                catch(_:Exception){true}
            if(active.remove(params.jobId,params))jobFinished(params,retry&&params.jobId==1704&&WdPower.enabled(this))
        }.start()
        return true
    }
    override fun onStopJob(params:JobParameters):Boolean {
        active.remove(params.jobId,params)
        return WdNotificationAccess.mayDeliver(this)&&params.jobId==1704
    }
}
