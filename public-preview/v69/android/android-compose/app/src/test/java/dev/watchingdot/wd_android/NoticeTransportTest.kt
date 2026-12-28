package dev.watchingdot.wd_android

import android.app.NotificationManager
import org.json.JSONObject
import org.junit.Test
import org.junit.Assume.assumeTrue
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File
import java.net.URL
import java.security.KeyStore
import java.security.cert.CertificateFactory
import java.util.Base64
import java.util.concurrent.TimeUnit
import javax.net.ssl.*

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class NoticeTransportTest {
    @Test fun pairedDesktopWhileBrowserDisabled(){
        val executable=System.getenv("WD_NOTICE_LAB")
        assumeTrue(!executable.isNullOrBlank())
        val file=File(executable!!)
        check(file.name=="NoticeCheck.exe" && file.isFile)
        // Run the isolated Windows fixture through the validated no-window guard.
        // It preserves the stdin/stdout protocol, supplies private writable temp,
        // logs failures and closes its whole child job if the test is interrupted.
        val guardPath=System.getenv("WD_NOTICE_LAB_GUARD")
        assumeTrue(!guardPath.isNullOrBlank())
        val guard=File(guardPath!!)
        check(guard.isFile){"WD NoticeCheck guard not installed; do not launch the old fixture directly"}
        val process=ProcessBuilder(guard.absolutePath,file.absolutePath)
            .redirectError(ProcessBuilder.Redirect.INHERIT).start()
        try {
            val input=process.inputStream.bufferedReader()
            val handshake=JSONObject(checkNotNull(input.readLine()))
            val cert=CertificateFactory.getInstance("X.509").generateCertificate(Base64.getDecoder().decode(handshake.getString("cert")).inputStream())
            val store=KeyStore.getInstance(KeyStore.getDefaultType()).apply { load(null,null); setCertificateEntry("wd-lab",cert) }
            val trust=TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm()).apply { init(store) }
            val tls=SSLContext.getInstance("TLS").apply { init(null,trust.trustManagers,null) }
            lateinit var pageTime:NoticePageTime
            fun request(path:String,token:String?=null,body:JSONObject?=null):JSONObject {
                val start=android.os.SystemClock.elapsedRealtime()
                val link=URL("https://127.0.0.1:29468/api/wd/v1/"+path).openConnection(java.net.Proxy.NO_PROXY) as HttpsURLConnection
                try {
                    link.sslSocketFactory=tls.socketFactory
                    link.instanceFollowRedirects=false
                    link.connectTimeout=4000;link.readTimeout=4000
                    if(token!=null)link.setRequestProperty("Authorization","Bearer "+token)
                    if(body!=null){
                        link.doOutput=true
                        link.setRequestProperty("Content-Type","application/json")
                        link.outputStream.use { it.write(body.toString().toByteArray()) }
                    }
                    check(link.responseCode==200){"HTTP "+link.responseCode}
                    if(token!=null && body==null)pageTime=checkNotNull(NoticePageTime.from(link.date,start,android.os.SystemClock.elapsedRealtime()))
                    return JSONObject(link.inputStream.bufferedReader().use{it.readText()})
                } finally { link.disconnect() }
            }
            val paired=request("pair",body=JSONObject().put("invite",handshake.getString("invite")))
            val peer=paired.getString("device")
            check(peer==handshake.getString("peer"))
            val token=paired.getString("token")
            val c=org.robolectric.RuntimeEnvironment.getApplication()
            val nm=c.getSystemService(NotificationManager::class.java)
            val templates=WdNotices.templates(c)
            val commands=process.outputStream.bufferedWriter().apply { write("paired\n");flush() }
            var cursor=0L

            for(scenario in listOf("qa","live","lost")){
                val kind=if(scenario=="lost")"live" else scenario
                var tag:String?=null
                if(kind=="live"){
                    commands.write(WdNotices.authorize(peer,"隔离协议验证")+"\n")
                    commands.flush()
                }
                val ops=if(scenario=="lost")listOf("begin") else listOf("begin","update",if(kind=="qa")"cancel" else "end")
                for(op in ops){
                    val epoch=System.nanoTime()
                    val end=System.nanoTime()+TimeUnit.SECONDS.toNanos(10)
                    var command:NoticeCommand?=null
                    while(command==null && System.nanoTime()<end){
                        val page=request("device/events?after=$cursor&limit=50",token)
                        val rows=page.getJSONArray("events")
                        for(i in 0 until rows.length()){
                            val event=rows.getJSONObject(i)
                            check(event.getLong("seq")>cursor)
                            cursor=event.getLong("seq")
                            if(event.getString("source")=="big")command=NoticeCommand.parse(event,peer,pageTime.now(),templates)
                        }
                        check(cursor==page.getLong("nextAfter"))
                        if(command==null)Thread.sleep(750)
                    }
                    val cmd=checkNotNull(command)
                    check(cmd.op==op && cmd.spec.kind==kind)
                    val received=System.nanoTime()
                    val status=WdNotices.apply(c,cmd,peer,pageTime::now)
                    val posted=System.nanoTime()
                    if(op=="cancel"||op=="end")check(nm.activeNotifications.none{it.tag==tag})else{
                        val current=nm.activeNotifications.single { it.tag?.startsWith("wd.activity.")==true }
                        check(tag==null||current.tag==tag)
                        tag=current.tag
                        check(current.notification.extras.getString("wd.token")==cmd.token)
                    }
                    val response=JSONObject().put("token",cmd.token).put("op",op).put("status",status)
                        .put("at",pageTime.now()).put("allowed",WdNotices.allowed(c))
                    val receipt=request("device/events",token,JSONObject().put("kind","text").put("id","wdack."+cmd.token).put("body","WDA1 "+response))
                    check(receipt.getString("source")==peer && receipt.getString("target")=="big")
                    val returned=System.nanoTime()
                    val confirmed=input.readLine().split(" ")
                    check(confirmed[0]=="verified-"+op)
                    if(scenario!="lost") {
                        val bigMs=confirmed[1].toLong()
                        check(bigMs in 1..17999)
                        println("LAB seq=$cursor scenario=$scenario op=$op waitAndFetchMs="+(received-epoch)/1000000+
                            " applyMs="+(posted-received)/1000000+" ackRoundTripMs="+(returned-posted)/1000000+" controllerMs="+bigMs)
                    }
                }
            }
            // Intentionally do not read or acknowledge the final update.
            check(input.readLine()=="timeout-closed")
            check(nm.activeNotifications.any { it.tag?.startsWith("wd.activity.")==true })
            org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idleFor(46,TimeUnit.SECONDS)
            check(nm.activeNotifications.none { it.tag?.startsWith("wd.activity.")==true })
            check(process.waitFor(8,TimeUnit.SECONDS) && process.exitValue()==0)
        } finally {
            process.outputStream.close()
            if(!process.waitFor(4,TimeUnit.SECONDS))process.destroy()
        }
    }
}
