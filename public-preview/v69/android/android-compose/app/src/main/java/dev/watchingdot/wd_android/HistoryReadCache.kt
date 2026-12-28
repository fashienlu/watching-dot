package dev.watchingdot.wd_android

import java.util.LinkedHashMap
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CancellationException

/** Per-model memory-only cache, bounded by entry count and character budget.
 * Exact authenticated ciphertext plus original AAD purpose is the identity.
 * A miss never holds the cache lock during keystore work. Older full reads
 * may reuse recent entries but cannot evict them. No credential cache or disk writes. */
internal class HistoryReadCache(private val maxEntries:Int=768,private val maxChars:Int=2_000_000){
    private data class Entry(val cipher:String,val clear:String){val chars get()=cipher.length+clear.length}
    private val entries=LinkedHashMap<String,Entry>(16,0.75f,true)
    private var chars=0
    private var generation=0L
    init{require(maxEntries>0&&maxChars>0)}
    @Synchronized fun clear(){generation++;entries.clear();chars=0}
    @Synchronized fun size()=entries.size
    @Synchronized fun retainedChars()=chars
    fun reader(retain:Boolean,decrypt:(String,String)->String):(String,String)->String {
        val epoch=synchronized(this){generation}
        return {cipher,purpose->openAt(cipher,purpose,retain,decrypt,epoch)}
    }
    fun open(cipher:String,purpose:String,retain:Boolean,decrypt:(String,String)->String):String =
        reader(retain,decrypt)(cipher,purpose)
    private fun openAt(cipher:String,purpose:String,retain:Boolean,decrypt:(String,String)->String,epoch:Long):String {
        synchronized(this){
            if(epoch!=generation)throw CancellationException("history cache session cleared")
            entries[purpose]?.takeIf{it.cipher==cipher}?.let{return it.clear}
        }
        val clear=decrypt(cipher,purpose)
        if(retain){synchronized(this){
            if(epoch==generation){
                val entry=Entry(cipher,clear)
                entries.remove(purpose)?.let{chars-=it.chars}
                if(entry.chars<=maxChars){
                    entries[purpose]=entry;chars+=entry.chars
                    while(entries.size>maxEntries||chars>maxChars){val oldest=entries.entries.iterator();val stale=oldest.next();chars-=stale.value.chars;oldest.remove()}
                }
            }
        }}
        return clear
    }
}

/** A file picker suspends history enrichment without restarting its cursor. */
internal class HistoryReadGate(private val maxPauseMs:Long=420_000L) {
    private val pausedAt=AtomicLong(0L)
    init{require(maxPauseMs>0)}
    fun pause(){pausedAt.compareAndSet(0L,System.nanoTime().let{if(it==0L)1L else it})}
    fun resume(){pausedAt.set(0L)}
    fun checkpoint(active:()->Unit){
        active()
        while(true){
            val start=pausedAt.get()
            if(start==0L)return
            // UI picker ticket is 5min plus bounded upload/queue; abandoned
            // picker must never keep an IO worker alive indefinitely.
            if(System.nanoTime()-start>=java.util.concurrent.TimeUnit.MILLISECONDS.toNanos(maxPauseMs))
                throw CancellationException("history picker pause limit")
            try{Thread.sleep(minOf(200L,maxPauseMs))}catch(e:InterruptedException){Thread.currentThread().interrupt();throw CancellationException("history interrupted").apply{initCause(e)}}
            active()
        }
    }
}