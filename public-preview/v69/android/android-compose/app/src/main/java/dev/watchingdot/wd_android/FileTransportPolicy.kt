package dev.watchingdot.wd_android

import java.net.HttpURLConnection
import java.util.concurrent.ScheduledThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.io.Closeable
import java.util.concurrent.atomic.AtomicBoolean

/** Only exact attachment routes get the longer bounded transport window. */
internal object FileTransportPolicy {
    const val CONNECT_MS=5000
    const val NORMAL_READ_MS=6000
    const val WAKE_READ_MS=30000
    const val FILE_READ_MS=45000
    const val FILE_TOTAL_MS=90000L
    fun file(path:String,method:String,upload:Boolean,download:Boolean)=
        upload && !download && method=="POST" && path=="/api/wd/v1/device/files" ||
        download && !upload && method=="GET" && path.startsWith("/api/wd/v1/device/files/") &&
            path.removePrefix("/api/wd/v1/device/files/").matches(Regex("[A-Za-z0-9_-]{1,128}"))
    fun configure(conn:HttpURLConnection,path:String,file:Boolean){
        conn.connectTimeout=CONNECT_MS
        conn.readTimeout=when{
            file->FILE_READ_MS
            path.startsWith("/api/wd/v1/device/wake?")->WAKE_READ_MS
            else->NORMAL_READ_MS
        }
    }

    // A socket read timeout does not bound every possible stalled upload write.
    // Create a daemon only while a file watchdog is needed; scheduled task is removed on close.
    private val timer by lazy {
        ScheduledThreadPoolExecutor(1){task->Thread(task,"wd-file-deadline").apply{isDaemon=true}}.apply{
            setRemoveOnCancelPolicy(true)
            setKeepAliveTime(10,TimeUnit.SECONDS)
            allowCoreThreadTimeOut(true)
        }
    }
    class Deadline internal constructor(conn:HttpURLConnection,totalMs:Long):Closeable{
        private val started=System.nanoTime()
        private val limitNanos=TimeUnit.MILLISECONDS.toNanos(totalMs)
        private val expired=AtomicBoolean(false)
        private val completed=AtomicBoolean(false)
        private val task=timer.schedule({
            if(completed.compareAndSet(false,true)){
                expired.set(true)
                runCatching{conn.disconnect()}
            }
        },totalMs,TimeUnit.MILLISECONDS)
        fun check(){
            if(expired.get() || System.nanoTime()-started>=limitNanos)throw java.net.SocketTimeoutException("File transfer deadline")
        }
        override fun close(){
            completed.set(true)
            task.cancel(false)
        }
    }
    fun deadline(conn:HttpURLConnection,totalMs:Long=FILE_TOTAL_MS):Deadline {
        require(totalMs in 1..FILE_TOTAL_MS)
        return Deadline(conn,totalMs)
    }
}

