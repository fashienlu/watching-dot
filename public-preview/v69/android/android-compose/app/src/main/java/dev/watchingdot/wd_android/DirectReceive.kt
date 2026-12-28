package dev.watchingdot.wd_android

import android.content.Context
import android.system.Os
import kotlinx.coroutines.*
import org.json.JSONObject
import java.io.*
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicBoolean

// Only an enrolled, in-process application can opt in. No intent extras, preferences or LAN TXT keys.
internal interface DirectProvider {
    fun enrolledConnection():DirectConnection?
}
internal data class IncomingDocument(val name:String,val size:Long,val hash:String) {
    fun manifest():String {
        require(size in 0L..(64L shl 30) && hash.matches(Regex("[A-F0-9]{64}")))
        val file=DirectUpload.component(name)
        val canonical="""[{"Path":"$file","Size":$size,"Hash":"$hash","Directory":false}]"""
        return DirectUpload.hex(MessageDigest.getInstance("SHA-256").digest(canonical.toByteArray(Charsets.UTF_8)))
    }
}
private val receiving=AtomicBoolean(false)
internal suspend fun DirectConnection.receiveDocument(c:Context,expected:IncomingDocument):File {
    check(receiving.compareAndSet(false,true))
    try {
        val client=clientPin
        val server=serverPin
        require(listOf(client,server).all{it.matches(Regex("[A-F0-9]{64}"))})
        val digest=expected.manifest()
        val intent=JSONObject().put("upload",false).put("certificate",client)
            .put("entries",1).put("bytes",expected.size).put("manifest",digest)
        return transfer(intent) { socket,guard ->
            DirectUpload.verifySocket(socket,server,client)
            guard()
            val input=DataInputStream(socket.inputStream)
            val output=DataOutputStream(socket.outputStream)
            val length=input.readLong()
            require(length in 1L..16384L)
            val meta=ByteArray(length.toInt())
            input.readFully(meta)
            val offer=JSONObject(String(meta,Charsets.UTF_8))
            val items=offer.getJSONArray("Items")
            require(offer.getInt("Version")==1 && items.length()==1)
            val item=items.getJSONObject(0)
            require(!item.getBoolean("Directory") && item.getString("Path")==expected.name &&
                item.getLong("Size")==expected.size && item.getString("Hash")==expected.hash)
            // Only digest-derived paths inside app-private storage. No external storage grants.
            val dir=File(c.noBackupFilesDir,"wd-direct/$server")
            check(dir.mkdirs() || dir.isDirectory)
            val committed=File(dir,digest)
            val partial=File(dir,"$digest.part")
            val complete=committed.exists()
            val selected=if(complete)committed else partial
            val buffer=ByteArray(256*1024)
            RandomAccessFile(selected,if(complete)"r" else "rw").use { file ->
                val offset=file.length()
                require(offset<=expected.size && (!complete || offset==expected.size))
                check(dir.usableSpace>=expected.size-offset+(128L shl 20))
                guard()
                output.writeLong(offset);output.flush()
                file.seek(offset)
                while(file.filePointer<expected.size){
                    guard()
                    val count=input.read(buffer,0,minOf(buffer.size.toLong(),expected.size-file.filePointer).toInt())
                    if(count<=0)throw EOFException()
                    guard()
                    file.write(buffer,0,count)
                }
                if(!complete)file.fd.sync()
                val sha=MessageDigest.getInstance("SHA-256")
                file.seek(0)
                while(true){
                    guard()
                    val count=file.read(buffer)
                    if(count<0)break
                    sha.update(buffer,0,count)
                }
                if(DirectUpload.hex(sha.digest())!=expected.hash){
                    if(!complete)file.setLength(0)
                    throw IOException("Digest mismatch")
                }
            }
            guard()
            if(!complete){
                Os.link(partial.absolutePath,committed.absolutePath)
                Os.remove(partial.absolutePath)
            }
            output.writeLong(1L);output.flush()
            committed
        }
    } finally {receiving.set(false)}
}
