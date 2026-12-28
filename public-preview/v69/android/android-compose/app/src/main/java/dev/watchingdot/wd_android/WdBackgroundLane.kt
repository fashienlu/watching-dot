package dev.watchingdot.wd_android

import java.util.concurrent.atomic.AtomicBoolean

/** One background drainer; an existing worker yields between requests to explicit realtime. */
internal class WdBackgroundLane {
    private val occupied=AtomicBoolean(false)
    fun acquire():Boolean=occupied.compareAndSet(false,true)
    fun release(){check(occupied.compareAndSet(true,false))}
    fun mayContinue(active:Boolean,foreground:Boolean)=active&&!foreground
}
