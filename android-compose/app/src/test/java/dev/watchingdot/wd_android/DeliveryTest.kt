package dev.watchingdot.wd_android

import org.junit.Assert.*
import org.junit.Test

class DeliveryTest {
    @Test fun completesAllSuccessfulPagesInOneRun() {
        var queued = 29
        var batches = 0
        Delivery.drain({ true }) {
            batches++
            queued = (queued - 12).coerceAtLeast(0)
            queued > 0
        }
        assertEquals(3, batches)
        assertEquals(0, queued)
    }
    @Test fun failureKeepsUnacknowledgedTail() {
        val pending = (1..26).toMutableList()
        assertThrows(IllegalStateException::class.java) {
            Delivery.drain({ true }) {
                if (pending.first() == 13) error("synthetic transport failure")
                repeat(12) { pending.removeAt(0) }
                pending.isNotEmpty()
            }
        }
        assertEquals((13..26).toList(), pending)
    }
    @Test fun stoppedJobDoesNotTakeAnotherPage() {
        var count = 0
        Delivery.drain({ count < 1 }) { count++; true }
        assertEquals(1, count)
    }
    @Test fun retryPolicy() {
        assertTrue(Delivery.transient(429))
        assertTrue(Delivery.transient(503))
        assertFalse(Delivery.transient(403))
        assertFalse(Delivery.transient(200))
        assertEquals(92000L, Delivery.deadline(2000, "90"))
        assertEquals(120000L, Delivery.deadline(2000, "Thu, 01 Jan 1970 00:02:00 GMT"))
        assertEquals(32000L, Delivery.deadline(2000, null))
    }
}
