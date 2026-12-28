package dev.watchingdot.wd_android

import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.*
import org.json.JSONObject
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.SSLSocket

internal class EnrolledProvider private constructor(
    private val app:WdApp,private val epoch:Long,private val peer:DirectPeer
):DirectProvider {
    data class Request(val device:String,val nonce:String,val binding:String)
    private data class Grant(val request:Request,val deadline:Long)
    private var grant by mutableStateOf<Grant?>(null)
    @Volatile private var pending:Request?=null
    @Volatile private var closed=false
    private val busy=AtomicBoolean(false)
    val route get()=peer.route

    companion object {
        suspend fun install(app:WdApp):EnrolledProvider=withContext(Dispatchers.IO){
            check(directFixtureEnabled)
            val epoch=WdPower.ticket(app)
            val host=DirectHost.parse(WdClient.directHost(app))
            val provider=EnrolledProvider(app,epoch,DirectPeer(app,host))
            ensureActive()
            synchronized(app){
                WdPower.requireCurrent(app,epoch)
                check(app.directProvider==null)
                app.installDirect(provider)
            }
            provider
        }
    }
    private fun requireLive(){
        check(!closed && app.directProvider===this && peer.host.expires>System.currentTimeMillis()/1000)
        WdPower.requireCurrent(app,epoch)
    }
    private fun registration(nonce:String?=null)=WdClient.directRegistration(
        app,peer.clientPin,peer.binding,peer.host.session,nonce)
    private fun request(data:JSONObject):Request {
        val r=Request(data.getString("device"),data.getString("nonce"),data.getString("binding"))
        check(r.device==peer.host.device && r.nonce.matches(directId) && r.binding==peer.binding)
        check(data.getLong("expires") in (System.currentTimeMillis()/1000+1)..peer.host.expires)
        return r
    }

    // Cancellation must interrupt blocking TLS reads/writes, even while waiting
    // for the independent Windows owner confirmation. No idle jobs or polling.
    private suspend fun <T> exclusive(block:suspend ()->T):T=withContext(Dispatchers.IO){
        check(busy.compareAndSet(false,true))
        try {
            coroutineScope {
                val watcher=launch(start=CoroutineStart.UNDISPATCHED){
                    try{awaitCancellation()}finally{peer.abort()}
                }
                try{requireLive();block()}finally{watcher.cancel()}
            }
        }finally{busy.set(false)}
    }

    suspend fun register(show:suspend (Request)->Unit)=exclusive {
        check(grant==null)
        val proposal=registration()
        val receipt=request(proposal)
        // Lost responses cannot activate a new provider against an already
        // active grant. Withdraw the old host and pair again in that case.
        pending=receipt
        check(!proposal.getBoolean("active"))
        withContext(Dispatchers.Main){show(receipt)}
        val job=currentCoroutineContext()
        peer.open(true,receipt.nonce){job.ensureActive();requireLive()}.use {
            val start=SystemClock.elapsedRealtime()
            val confirmed=registration()
            check(confirmed.getBoolean("active") && request(confirmed)==receipt)
            val ttl=confirmed.getLong("expires")-System.currentTimeMillis()/1000
            check(ttl in 1L..3600L)
            withContext(Dispatchers.Main){
                requireLive()
                check(pending==receipt)
                grant=Grant(receipt,start+ttl*1000L)
            }
        }
    }
    fun forget(){
        closed=true
        grant=null
        peer.abort()
    }
    suspend fun revoke():Boolean {
        val request=pending
        synchronized(app){if(app.directProvider===this)app.installDirect(null)}
        if(request==null)return false
        return withContext(Dispatchers.IO){
            val response=registration(request.nonce)
            response.optBoolean("revoked") && !response.getBoolean("active") &&
                response.getString("nonce")==request.nonce && response.getString("device")==request.device
        }
    }

    suspend fun awaitExpiry(){
        val captured=grant
        val wait=captured?.let{it.deadline-SystemClock.elapsedRealtime()}
            ?: (peer.host.expires*1000L-System.currentTimeMillis())
        delay(wait.coerceAtLeast(1))
        synchronized(app){
            if(app.directProvider===this && grant===captured)app.installDirect(null)
        }
    }

    override fun enrolledConnection():DirectConnection? {
        val live=grant?:return null
        if(closed || SystemClock.elapsedRealtime()>=live.deadline)return null
        return object:DirectConnection {
            override val clientPin=peer.clientPin
            override val serverPin=peer.serverPin
            private fun guard(){
                requireLive()
                check(grant===live && SystemClock.elapsedRealtime()<live.deadline)
            }
            override suspend fun nextIncoming():IncomingDocument?=exclusive {
                guard()
                val data=peer.refresh().optJSONObject("offer")?:return@exclusive null
                val file=IncomingDocument(data.getString("name"),data.getLong("bytes"),data.getString("sha256"))
                check(file.manifest()==data.getString("manifest"))
                guard()
                file
            }
            override suspend fun <T> transfer(intent:JSONObject,body:(SSLSocket,()->Unit)->T):T=exclusive {
                guard()
                check(intent.getString("certificate")==clientPin)
                val ticket=WdClient.directRequests(app,intent).getJSONObject("ticket")
                val id=ticket.getString("id")
                val expires=ticket.getLong("expires")
                val ttl=expires-System.currentTimeMillis()/1000
                check(id.matches(directId) && ttl in 1L..300L && !ticket.getBoolean("approved"))
                val deadline=SystemClock.elapsedRealtime()+ttl*1000L
                val job=currentCoroutineContext()
                fun checkActive(){
                    job.ensureActive()
                    guard()
                    check(SystemClock.elapsedRealtime()<deadline && System.currentTimeMillis()/1000<expires)
                }
                fun matches(row:JSONObject){
                    check(row.getString("id")==id && row.getString("device")==live.request.device &&
                        row.getLong("expires")==expires)
                    val actual=row.getJSONObject("intent")
                    check(listOf("certificate","manifest","entries","bytes","upload")
                        .all{actual.get(it).toString()==intent.get(it).toString()})
                }
                matches(ticket)
                while(true){
                    checkActive()
                    val rows=WdClient.directRequests(app).getJSONArray("tickets")
                    val row=(0 until rows.length()).map{rows.getJSONObject(it)}.single{it.getString("id")==id}
                    matches(row)
                    if(row.getBoolean("approved"))break
                    delay(1500)
                }
                // Windows checks the claimed lease for every block. Android
                // independently checks expiry, local revocation and power state.
                peer.open(false,id,::checkActive).use{socket->body(socket,::checkActive)}
            }
        }
    }
}
