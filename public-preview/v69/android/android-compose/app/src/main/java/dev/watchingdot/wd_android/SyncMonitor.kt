package dev.watchingdot.wd_android

internal enum class LockStage { NETWORK, HISTORY, CAPTURE, COMMIT, OTHER }

internal class SyncMonitor {
    internal data class Owner(val category:LockStage,val since:Long)
    @Volatile internal var owner:Owner?=null
    private val last=java.util.concurrent.atomic.AtomicLong(-1)
    internal fun report(observed:Owner,wait:Long,held:Long,phase:String) {
        val now=android.os.SystemClock.elapsedRealtime()
        val previous=last.get()
        if(previous>=0 && now-previous<5000)return
        if(last.compareAndSet(previous,now))
            android.util.Log.i("WdSyncDiag","phase=lock-$phase owner=${observed.category} waitMs=$wait holdMs=$held")
    }
    inline fun <T> enter(category:LockStage,foreground:Boolean=false,block:()->T):T {
        if(Thread.holdsLock(this))return stage(category,block)
        val start=System.nanoTime()
        val seen=owner
        if(foreground && seen!=null)report(seen,0,((start-seen.since)/1000000).coerceAtLeast(0),"waiting")
        return synchronized(this){
            val acquired=System.nanoTime()
            val current=Owner(category,acquired)
            owner=current
            try {block()} finally {
                val held=(System.nanoTime()-acquired)/1000000
                owner=null
                val wait=(acquired-start)/1000000
                if(wait>=500 || held>=500)report(current,wait,held,"finished")
            }
        }
    }
    inline fun <T> stage(category:LockStage,block:()->T):T {
        if(!Thread.holdsLock(this))return block()
        val previous=checkNotNull(owner)
        owner=previous.copy(category=category)
        try{return block()}finally{owner=previous}
    }
}
