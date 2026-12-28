package dev.watchingdot.wd_android
import java.net.InetSocketAddress
import java.net.URL
import java.net.HttpURLConnection
import java.net.SocketTimeoutException
import java.security.KeyStore
import java.security.MessageDigest
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import javax.net.ssl.SSLContext
import javax.net.ssl.KeyManagerFactory
import javax.net.ssl.HttpsURLConnection
import org.junit.Test
import org.junit.Assert.*

class FileTransportPolicyTest {
    private class Fixture:AutoCloseable{
        private val store=KeyStore.getInstance("PKCS12").apply{
            checkNotNull(FileTransportPolicyTest::class.java.getResourceAsStream("/qa-file-loopback.p12")).use{
                load(it,"qa-loopback-only".toCharArray())
            }
        }
        private val km=KeyManagerFactory.getInstance(KeyManagerFactory.getDefaultAlgorithm()).apply{init(store,"qa-loopback-only".toCharArray())}
        private val tls=SSLContext.getInstance("TLS").apply{init(km.keyManagers,null,null)}
        private val pin=MessageDigest.getInstance("SHA-256").digest(store.getCertificate("qa-loopback").encoded).joinToString(""){"%02x".format(it)}
        private val server=tls.serverSocketFactory.createServerSocket().apply{bind(InetSocketAddress("127.0.0.1",0))}
        private val worker=Executors.newSingleThreadExecutor{r->Thread(r,"qa-fixture").apply{isDaemon=true}}
        val received=CountDownLatch(1)
        val requests=AtomicInteger()
        val size=AtomicInteger()
        val sha=AtomicReference<String>()
        init {
            worker.submit {
                try{
                    server.accept().use{socket->
                        requests.incrementAndGet()
                        socket.soTimeout=15000
                        val input=java.io.BufferedInputStream(socket.getInputStream())
                        val head=java.io.ByteArrayOutputStream()
                        while(head.size()<16384){
                            val c=input.read()
                            check(c>=0)
                            head.write(c)
                            if(c==10 && head.size()>=4 && head.toString("ISO-8859-1").endsWith("\r\n\r\n"))break
                        }
                        val headers=head.toString("ISO-8859-1")
                        val length=headers.lineSequence().first{it.startsWith("Content-Length:",true)}.substringAfter(':').trim().toInt()
                        check(length in 1..8_388_609)
                        val digest=MessageDigest.getInstance("SHA-256")
                        val buf=ByteArray(65536);var n=0
                        while(n<length){val read=input.read(buf,0,minOf(buf.size,length-n));check(read>0);n+=read;digest.update(buf,0,read)}
                        size.set(n);sha.set(digest.digest().joinToString(""){"%02x".format(it)})
                        received.countDown()
                        Thread.sleep(7200) // synthetic slow receipt after exact body fully arrived
                        val response=("QA "+n+" "+sha.get()).toByteArray()
                        val out=socket.getOutputStream()
                        out.write(("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: "+response.size+"\r\nConnection: close\r\n\r\n").toByteArray())
                        out.write(response);out.flush()
                    }
                }catch(e:Exception){println("qa loopback server "+e.javaClass.simpleName+": "+e.message)}
            }
        }
        fun connection()=(URL("https://127.0.0.1:"+server.localPort+"/api/wd/v1/device/files").openConnection(java.net.Proxy.NO_PROXY) as HttpsURLConnection).apply{
            sslSocketFactory=WdTls.socketFactory(pin)
            instanceFollowRedirects=false
            useCaches=false
            setRequestProperty("Connection","close")
            requestMethod="POST";doOutput=true
            setRequestProperty("Content-Type","application/octet-stream")
        }
        override fun close(){server.close();worker.shutdownNow()}
    }
    private val path="/api/wd/v1/device/files"
    private val data=ByteArray(8_388_608){(it%251).toByte()}
    private val expected=MessageDigest.getInstance("SHA-256").digest(data).joinToString(""){"%02x".format(it)}
    private fun send(f:Fixture,newPolicy:Boolean):String {
        val c=f.connection()
        val isFile=FileTransportPolicy.file(path,"POST",true,false)
        check(isFile)
        if(newPolicy)FileTransportPolicy.configure(c,path,true)
        else {c.connectTimeout=5000;c.readTimeout=6000} // v53 unchanged baseline
        val timer=if(newPolicy)FileTransportPolicy.deadline(c) else null
        try{
            c.setFixedLengthStreamingMode(data.size)
            c.outputStream.use{stream->for(offset in data.indices step 65536){
                timer?.check();stream.write(data,offset,minOf(65536,data.size-offset))
            }}
            timer?.check()
            assertEquals(200,c.responseCode)
            val result=c.inputStream.bufferedReader().use{it.readText()}
            timer?.check()
            return result
        }finally{timer?.close();c.disconnect()}
    }
    @Test fun actualTlsFileReceiptOldTimeoutNewWindow(){
        val start=System.nanoTime()
        Fixture().use{f->
            assertThrows(SocketTimeoutException::class.java){send(f,false)}
            assertTrue(f.received.await(1,TimeUnit.SECONDS))
            assertEquals(data.size,f.size.get())
            assertEquals(expected,f.sha.get())
            assertEquals(1,f.requests.get())
        }
        val oldMs=(System.nanoTime()-start)/1000000
        val newer=System.nanoTime()
        Fixture().use{f->
            assertEquals("QA "+data.size+" "+expected,send(f,true))
            assertEquals(data.size,f.size.get())
            assertEquals(expected,f.sha.get())
            assertEquals(1,f.requests.get())
        }
        val newMs=(System.nanoTime()-newer)/1000000
        println("actual loopback TLS 8MiB slow-receipt: baseline timeout "+oldMs+"ms; file window success "+newMs+"ms; one request each, exact SHA")
    }
    @Test fun onlyExactFileRoutesGetExtendedWindow(){
        val c=object:HttpURLConnection(URL("http://127.0.0.1")){override fun connect(){};override fun disconnect(){};override fun usingProxy()=false}
        assertTrue(FileTransportPolicy.file(path,"POST",true,false))
        assertTrue(FileTransportPolicy.file(path+"/qa_123","GET",false,true))
        assertFalse(FileTransportPolicy.file(path+"/../admin","GET",false,true))
        assertFalse(FileTransportPolicy.file("/api/wd/v1/device/events","POST",true,false))
        FileTransportPolicy.configure(c,path,true);assertEquals(45000,c.readTimeout)
        FileTransportPolicy.configure(c,"/api/wd/v1/device/events",false);assertEquals(6000,c.readTimeout)
        FileTransportPolicy.configure(c,"/api/wd/v1/device/wake?after=1",false);assertEquals(30000,c.readTimeout)
        assertEquals(5000,c.connectTimeout)
    }
    @Test fun watchdogDisconnectsOnceAndCompletedTransferCancelsWatchdog(){
        fun fake(latch:CountDownLatch,n:AtomicInteger)=object:HttpURLConnection(URL("http://127.0.0.1")){
            override fun connect(){}
            override fun disconnect(){n.incrementAndGet();latch.countDown()}
            override fun usingProxy()=false
        }
        val n=AtomicInteger();val latch=CountDownLatch(1)
        FileTransportPolicy.deadline(fake(latch,n),50).use{deadline->
            assertTrue(latch.await(2,TimeUnit.SECONDS))
            assertThrows(SocketTimeoutException::class.java){deadline.check()}
            assertEquals(1,n.get())
        }
        val completed=AtomicInteger();val done=CountDownLatch(1)
        FileTransportPolicy.deadline(fake(done,completed),500).close()
        assertFalse(done.await(600,TimeUnit.MILLISECONDS))
        assertEquals(0,completed.get())
    }
}

