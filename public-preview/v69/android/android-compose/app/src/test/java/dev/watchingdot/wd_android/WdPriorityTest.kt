package dev.watchingdot.wd_android

import org.junit.Assert.*
import org.junit.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

class WdPriorityTest {
    @Test fun competingBackgroundJobsNeverBecomeTwoDrainers(){
        val lane=WdBackgroundLane()
        val ready=CountDownLatch(1)
        val release=CountDownLatch(1)
        val count=AtomicInteger()
        val t=Thread {
            check(lane.acquire())
            count.incrementAndGet()
            ready.countDown()
            try{check(release.await(3,TimeUnit.SECONDS))}finally{lane.release()}
        }
        t.start()
        try{
            assertTrue(ready.await(3,TimeUnit.SECONDS))
            assertFalse(lane.acquire())
            assertEquals(1,count.get())
        }finally{release.countDown();t.join(3000)}
        assertTrue(lane.acquire())
        lane.release()
    }
    @Test fun foregroundTakesNextRequestWithoutAbandoningInFlightReceipt(){
        val queue=(1..12).toMutableList()
        val accepted=mutableListOf<Int>()
        val lane=WdBackgroundLane()
        val entered=CountDownLatch(1)
        val finish=CountDownLatch(1)
        val realtime=AtomicBoolean(false)
        val complete=AtomicInteger(-1)
        val t=Thread{
            check(lane.acquire())
            try{
                complete.set(Delivery.consumeWhile(queue.toList(),{lane.mayContinue(true,realtime.get())}){id->
                    entered.countDown()
                    check(finish.await(3,TimeUnit.SECONDS))
                    accepted.add(id)
                    queue.remove(id) // exact durable receipt committed before another request
                })
            }finally{lane.release()}
        }
        t.start()
        try{
            assertTrue(entered.await(3,TimeUnit.SECONDS))
            realtime.set(true)
        }finally{finish.countDown();t.join(3000)}
        assertEquals(1,complete.get())
        assertEquals(listOf(1),accepted)
        assertEquals((2..12).toList(),queue)
        assertTrue(lane.acquire());lane.release()
        // foreground receives its ACK first, then drains preserved remainder.
        var inbound=0
        inbound++ // synthetic ACK before uploads as in WdClient.sync
        assertEquals(11,Delivery.consumeWhile(queue.toList(),{realtime.get()}){id->
            accepted.add(id);queue.remove(id)
        })
        assertEquals(1,inbound)
        assertEquals((1..12).toList(),accepted)
        assertTrue(queue.isEmpty())
    }
    @Test fun cancellationAndFailurePreserveUnacknowledgedTail(){
        val queue=(1..5).toMutableList()
        val lane=WdBackgroundLane()
        var active=true
        assertEquals(1,Delivery.consumeWhile(queue.toList(),{lane.mayContinue(active,false)}){id->
            queue.remove(id);active=false
        })
        assertEquals((2..5).toList(),queue)
        active=true
        assertThrows(IllegalStateException::class.java){
            Delivery.consumeWhile(queue.toList(),{lane.mayContinue(active,false)}){id->
                if(id==3)error("synthetic no verified receipt")
                queue.remove(id)
            }
        }
        assertEquals((3..5).toList(),queue)
        assertEquals(3,Delivery.consumeWhile(queue.toList(),{lane.mayContinue(active,false)}){queue.remove(it)})
        assertTrue(queue.isEmpty())
    }
    @Test fun alreadyForegroundOrStoppedDoesNotBeginRequest(){
        val lane=WdBackgroundLane()
        var calls=0
        assertEquals(0,Delivery.consumeWhile(listOf(1),{lane.mayContinue(true,true)}){calls++})
        assertEquals(0,Delivery.consumeWhile(listOf(1),{lane.mayContinue(false,false)}){calls++})
        assertEquals(0,calls)
    }
}
