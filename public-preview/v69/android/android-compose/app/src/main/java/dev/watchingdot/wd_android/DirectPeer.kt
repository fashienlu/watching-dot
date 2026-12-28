package dev.watchingdot.wd_android

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import com.watchingdotmobile.BuildConfig
import org.json.JSONObject
import java.io.IOException
import java.net.*
import java.security.*
import java.security.cert.CertificateException
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.security.spec.ECGenParameterSpec
import java.util.Date
import javax.net.ssl.*

internal val directFixtureEnabled get()=BuildConfig.DEBUG && BuildConfig.WD_DIRECT_FIXTURE &&
    Build.VERSION.SDK_INT>=26  // SSLParameters.endpointIdentificationAlgorithm

internal fun directSha(data:ByteArray)=DirectUpload.hex(MessageDigest.getInstance("SHA-256").digest(data))
internal val directId=Regex("[a-f0-9]{64}")

internal fun directAddress(raw:String):InetAddress {
    val p=raw.split('.').map{it.toInt().also{n->require(n in 0..255)}}
    require(p.size==4 && p.joinToString(".")==raw)
    require((p[0]==192 && p[1]==168 && p[2]==3 && p[3] in 1..254) ||
        (p[0]==100 && p[1] in 64..127))
    return InetAddress.getByAddress(ByteArray(4){p[it].toByte()})
}

internal data class DirectHost(val device:String,val session:String,val port:Int,
    val addresses:List<InetAddress>,val certificate:X509Certificate,val expires:Long) {
    companion object {
        fun parse(json:JSONObject):DirectHost {
            val device=json.getString("device")
            val session=json.getString("session")
            val port=json.getInt("port")
            val expires=json.getLong("expires")
            require(device.matches(Regex("[a-f0-9]{32}")) && session.matches(directId))
            require(port in 1024..65535 && expires-System.currentTimeMillis()/1000 in 1L..3600L)
            val ips=json.getJSONArray("addresses")
            require(ips.length() in 1..8)
            val ordered=(0 until ips.length()).map{directAddress(ips.getString(it))}
                .sortedBy{it.address[0].toInt()==100}
            require(ordered.distinct().size==ordered.size)
            val encoded=json.getString("certificate")
            require(encoded.length in 1..2732)
            val bytes=Base64.decode(encoded,Base64.NO_WRAP)
            require(bytes.size in 128..2048 && Base64.encodeToString(bytes,Base64.NO_WRAP)==encoded)
            val leaf=CertificateFactory.getInstance("X.509").generateCertificate(bytes.inputStream()) as X509Certificate
            leaf.checkValidity()
            require(leaf.encoded.contentEquals(bytes) && leaf.publicKey.algorithm=="EC")
            require(leaf.subjectAlternativeNames?.any{it[0]==2 && it[1]=="wd-direct.local"}==true)
            return DirectHost(device,session,port,ordered,leaf,expires)
        }
    }
}

// Keep the signing key inside AndroidKeyStore. Only the alias selected here can be
// offered, including when other apps or other WD features have certificates.
private class DirectIdentity(private val alias:String):X509ExtendedKeyManager() {
    private val store=KeyStore.getInstance("AndroidKeyStore").apply{load(null)}
    init {
        if(!store.containsAlias(alias)){
            val now=System.currentTimeMillis()
            val spec=KeyGenParameterSpec.Builder(alias,KeyProperties.PURPOSE_SIGN or KeyProperties.PURPOSE_VERIFY)
                .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
                .setDigests(KeyProperties.DIGEST_NONE,KeyProperties.DIGEST_SHA256,KeyProperties.DIGEST_SHA384,KeyProperties.DIGEST_SHA512)
                .setCertificateNotBefore(Date(now-300000L))
                .setCertificateNotAfter(Date(now+3650L*86400000L)).build()
            KeyPairGenerator.getInstance("EC","AndroidKeyStore").apply{initialize(spec)}.generateKeyPair()
        }
        check(store.isKeyEntry(alias))
    }
    val phone=(store.getCertificate(alias) as X509Certificate).apply{checkValidity()}
    override fun getPrivateKey(name:String?):PrivateKey? {
        if(name!=alias)return null
        val key=store.getKey(alias,null) as PrivateKey
        check(key.format==null && key.algorithm=="EC")
        return key
    }
    override fun getCertificateChain(name:String?)=if(name==alias)arrayOf(phone) else null
    override fun getClientAliases(type:String?,issuers:Array<out Principal>?)=if(type=="EC")arrayOf(alias) else null
    override fun chooseClientAlias(types:Array<out String>?,issuers:Array<out Principal>?,socket:Socket?)=
        alias.takeIf{types?.contains("EC")==true}
    override fun chooseEngineClientAlias(types:Array<out String>?,issuers:Array<out Principal>?,engine:SSLEngine?)=
        chooseClientAlias(types,issuers,null)
    override fun getServerAliases(type:String?,issuers:Array<out Principal>?):Array<String>?=null
    override fun chooseServerAlias(type:String?,issuers:Array<out Principal>?,socket:Socket?):String?=null
}

internal class DirectPeer(private val app:Context,val host:DirectHost) {
    private val identity=DirectIdentity("wd.direct.v1."+host.device)
    val clientPin=directSha(identity.phone.encoded)
    val serverPin=directSha(host.certificate.encoded)
    val binding=directSha(("WD-PAIR-1:"+clientPin+directSha(identity.phone.publicKey.encoded)+
        serverPin+directSha(host.certificate.publicKey.encoded)).toByteArray(Charsets.US_ASCII))
    private val trust=object:X509TrustManager {
        override fun getAcceptedIssuers()=emptyArray<X509Certificate>()
        override fun checkClientTrusted(chain:Array<out X509Certificate>?,authType:String?){
            throw CertificateException("Server only")
        }
        override fun checkServerTrusted(chain:Array<out X509Certificate>?,authType:String?){
            val leaf=chain?.firstOrNull()?:throw CertificateException("Missing leaf")
            leaf.checkValidity()
            // Exact leaf including the SAN checked by DirectHost.parse.
            if(!MessageDigest.isEqual(leaf.encoded,host.certificate.encoded))throw CertificateException("Unbound host")
        }
    }
    @Volatile private var active:Socket?=null
    @Volatile var route:String=""
        private set

    fun refresh():JSONObject {
        val reply=WdClient.directHost(app)
        check(DirectHost.parse(reply)==host)
        return reply
    }

    fun abort(){runCatching{active?.close()}}
    fun open(pair:Boolean,id:String,guard:()->Unit):SSLSocket {
        require(id.matches(directId))
        guard()
        refresh()
        val ctx=SSLContext.getInstance("TLS").apply{init(arrayOf(identity),arrayOf(trust),null)}
        for(ip in host.addresses){
            guard()
            val raw=Socket(Proxy.NO_PROXY)
            active=raw
            try {
                guard()
                // Fallback is allowed only before a TCP connection exists. Never
                // retry after TLS rejection, approval failure or a partial command.
                try {raw.connect(InetSocketAddress(ip,host.port),1700)}
                catch(e:IOException){raw.close();continue}
                raw.soTimeout=15000
                val tls=ctx.socketFactory.createSocket(raw,"wd-direct.local",host.port,true) as SSLSocket
                tls.useClientMode=true
                tls.enabledProtocols=tls.supportedProtocols.filter{it=="TLSv1.2" || it=="TLSv1.3"}.toTypedArray()
                tls.sslParameters=tls.sslParameters.apply{endpointIdentificationAlgorithm="HTTPS"}
                DirectUpload.authenticate(tls,serverPin,clientPin)
                guard()
                tls.soTimeout=if(pair)105000 else 15000
                val message=(if(pair)"PAIR " else "FILE ")+id+"\n"
                tls.outputStream.apply{write(message.toByteArray(Charsets.US_ASCII));flush()}
                val input=tls.inputStream
                check(input.read()==79 && input.read()==75 && input.read()==10)
                tls.soTimeout=15000
                guard()
                route=if(ip.address[0].toInt()==100)"私网" else "局域网"
                return tls
            }catch(e:Throwable){raw.close();throw e}
        }
        throw IOException("No approved route")
    }
}
