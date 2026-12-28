package dev.watchingdot.wd_android

import org.junit.Test
import org.junit.Assert.*
import org.json.JSONObject
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.junit.runner.RunWith
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class WdPriorityTimingTest {
    // Scale 25s command lifetime to 300ms and each 6s slow upload to 75ms.
    // Real thread scheduling/monitor wait is measured; network, receipt and clock are synthetic.
    private data class Result(val fetchWaitMs:Long,val status:String,val sent:Int,val pending:Int)
    private fun replay(newOwner:Boolean):Result{
        val monitor=Any()
        val lane=WdBackgroundLane()
        val first=CountDownLatch(1)
        val proceed=CountDownLatch(1)
        val fg=AtomicBoolean(false)
        val queue=(1..12).toMutableList()
        val worker=Thread {
            check(lane.acquire())
            try{
                synchronized(monitor){
                    val requests=queue.toList()
                    fun simulate(id:Int){
                        if(id==1){first.countDown();check(proceed.await(4,TimeUnit.SECONDS))}
                        Thread.sleep(75)
                        queue.remove(id) // verified synthetic receipt
                    }
                    if(newOwner)Delivery.consumeWhile(requests,{lane.mayContinue(true,fg.get())},::simulate)
                    else requests.forEach(::simulate) // v49 batch behavior: no per-request fg check
                }
            }finally{lane.release()}
        }
        worker.start()
        val elapsed:Long
        try{
            assertTrue(first.await(4,TimeUnit.SECONDS))
            val start=System.nanoTime()
            fg.set(true)
            proceed.countDown()
            // Foreground may fetch only when the actual shared monitor can be acquired.
            elapsed=synchronized(monitor){(System.nanoTime()-start)/1_000_000}
        }finally{proceed.countDown();worker.join(5000)}
        assertFalse(worker.isAlive)
        val status=if(elapsed>=300)"expired" else "posted"
        val prefs=RuntimeEnvironment.getApplication().getSharedPreferences("synthetic-priority-timing-$newOwner",0)
        prefs.edit().clear().commit()
        var ats=0
        val journal=AckJournal(prefs,{s,_->s},{s,_->s})
        fun send(body:String):JSONObject {
            check(body=="synthetic-$status")
            ats++
            return JSONObject().put("id","qa.1").put("source","qa").put("target","big").put("kind","text").put("seq",9)
        }
        journal.deliver("qa",1,"qa.1",::send){"synthetic-$status"}
        journal.deliver("qa",1,"qa.1",::send){error("must not republish")}
        check(ats==1)
        return Result(elapsed,status,ats,queue.size)
    }
    @Test fun delayedForegroundOldBatchExpiresButYieldedBatchStartsInTime(){
        val old=replay(false)
        val revised=replay(true)
        println("scaled synthetic: v49 "+old+"; v50 "+revised)
        assertEquals("expired",old.status)
        assertEquals(0,old.pending)
        assertEquals("posted",revised.status)
        assertEquals(11,revised.pending)
        assertEquals(1,revised.sent)
        assertTrue(old.fetchWaitMs>=600)
        assertTrue(revised.fetchWaitMs<300)
    }
}
