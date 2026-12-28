package dev.watchingdot.wd_android

import android.content.Context
import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import java.io.IOException
import java.net.URI

/** Native Media3 transport. HLS segments are bounded in memory; archive ranges
 * are fetched as needed, never as a whole recording or a disk cache. */
@OptIn(UnstableApi::class)
internal class WdMediaDataSource(
    private val context: Context,
    private val target: WdClient.MediaTarget,
    private val archiveBytes: Long
): BaseDataSource(true) {
    private var uri: Uri?=null
    private var route: URI?=null
    private var remaining=0L
    private var position=0L
    private var buffer=ByteArray(0)
    private var cursor=0
    private var started=false
    override fun getUri():Uri?=uri
    private fun <T> io(block:()->T):T=try{block()}catch(e:Exception){throw IOException("WD media unavailable",e)}
    override fun open(dataSpec:DataSpec):Long=io {
        check(!started&&dataSpec.httpMethod==DataSpec.HTTP_METHOD_GET&&dataSpec.httpBody==null)
        WdPower.requireCurrent(context,target.ticket)
        transferInitializing(dataSpec)
        val requested=URI(dataSpec.uri.toString())
        route=requested;uri=dataSpec.uri;position=dataSpec.position
        check(position>=0&&dataSpec.length!=0L)
        if(archiveBytes>0L){
            check(requested==target.uri&&position<=archiveBytes)
            remaining=if(dataSpec.length==C.LENGTH_UNSET.toLong())archiveBytes-position else minOf(archiveBytes-position,dataSpec.length)
            buffer=ByteArray(0);cursor=0
        }else{
            buffer=WdClient.mediaRead(context,target,requested)
            check(position<=buffer.size.toLong())
            cursor=position.toInt()
            val available=(buffer.size-cursor).toLong()
            remaining=if(dataSpec.length==C.LENGTH_UNSET.toLong())available else minOf(available,dataSpec.length)
        }
        started=true;transferStarted(dataSpec);remaining
    }
    override fun read(targetBuffer:ByteArray,offset:Int,length:Int):Int=io{
        WdPower.requireCurrent(context,target.ticket)
        if(length==0)return@io 0
        if(remaining==0L)return@io C.RESULT_END_OF_INPUT
        check(started&&remaining>0L)
        if(cursor==buffer.size){
            check(archiveBytes>0L)
            buffer=WdClient.mediaRead(context,target,checkNotNull(route),position,remaining,archiveBytes)
            cursor=0
        }
        val count=minOf(length,buffer.size-cursor,remaining.coerceAtMost(Int.MAX_VALUE.toLong()).toInt())
        check(count>0)
        buffer.copyInto(targetBuffer,offset,cursor,cursor+count)
        cursor+=count;position+=count;remaining-=count
        bytesTransferred(count);count
    }
    override fun close(){
        uri=null;route=null;remaining=0;position=0;buffer=ByteArray(0);cursor=0
        if(started){started=false;transferEnded()}
    }
    class Factory(private val c:Context,private val target:WdClient.MediaTarget,private val archiveBytes:Long):DataSource.Factory {
        override fun createDataSource():DataSource=WdMediaDataSource(c,target,archiveBytes)
    }
}
