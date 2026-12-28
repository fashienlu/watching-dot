package dev.watchingdot.wd_android

import android.os.SystemClock
import android.util.Log

/** Only phase, elapsed milliseconds and counts. Never identifiers, URLs, headers or text. */
internal object WdSyncDiag {
    private val last=mutableMapOf<String,Long>()
    @Synchronized fun event(phase:String,elapsed:Long=0,count:Int=0,status:Int=0) {
        val now=SystemClock.elapsedRealtime()
        val previous=last[phase]
        if(previous!=null && now-previous<5000L && elapsed<3000L)return
        last[phase]=now
        Log.i("WdSyncDiag","phase=$phase elapsedMs=$elapsed count=$count status=$status")
    }
    fun now()=SystemClock.elapsedRealtime()
    fun route(path:String)=when {
        path.startsWith("/api/wd/v1/device/wake?")->"wake"
        path.contains("/events")->"events"
        path.contains("/notification")->"notification"
        else->"request"
    }
}
