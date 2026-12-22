package dev.watchingdot.wd_android

import org.junit.Assert.*
import org.junit.Test

class ChatTest {
    @Test fun combinedSearch() {
        val photo = Message(42, false, "portrait.HEIC", true, 1700000000)
        assertTrue(photo.matches("PORT", photo.localDay(), "图片"))
        assertFalse(photo.matches("", "2000-01-01", "附件"))
        assertFalse(photo.copy(file=false).matches("", "", "图片"))
        assertFalse(photo.copy(file=false, notification=true).matches("", "", "文字"))
        assertTrue(photo.copy(file=false, notification=true).matches("trait", "", "通知"))
    }
    @Test fun fileLimit() {
        val bytes = ByteArray(8 * 1024 * 1024) { it.toByte() }
        assertArrayEquals(bytes, WdAttachmentRead.read(bytes.inputStream()))
        assertThrows(WdAttachmentRead.TooLarge::class.java) { WdAttachmentRead.read((bytes + 0.toByte()).inputStream()) }
        assertThrows(WdAttachmentRead.Empty::class.java) { WdAttachmentRead.read(byteArrayOf().inputStream()) }
    }
    @Test fun interruptRead() {
        var count = 0
        assertThrows(IllegalStateException::class.java) {
            WdAttachmentRead.read(ByteArray(65536).inputStream()) { check(++count < 3) }
        }
        assertEquals(3, count)
    }
    @Test fun permissionsRequirePowerPairAndScope() {
        val s = Snapshot(true, true, setOf("file:read"))
        assertTrue(s.allows("file:read"))
        assertFalse(s.allows("file:write"))
        assertFalse(s.copy(powered = false).allows("file:read"))
        assertFalse(s.copy(paired = null).allows("file:read"))
    }
    @Test fun retriesAreScopedToPayloadAndAcknowledgement() {
        val ids = RetryIds()
        val first = ids.next("sample", null)
        assertEquals(first, ids.next("sample", null))
        val upload = ids.next("sample", byteArrayOf(1))
        assertNotEquals(first, upload)
        assertNotEquals(upload, ids.next("sample", byteArrayOf(2)))
        ids.accepted(false)
        assertNotEquals(first, ids.next("sample", null))
    }
    @Test fun notificationHandoff() {
        val owner = WdNotificationOwner
        val component = "dev.watchingdot.wd_android.WdNotificationListener"
        val current = owner.REACT + "/" + component
        assertTrue(owner.mayInspect(owner.REACT, "sample.app", true, current))
        assertFalse(owner.mayInspect(owner.REACT, owner.REACT, true, current))
        assertFalse(owner.mayInspect(owner.REACT, "sample.app", false, current))
        assertFalse(owner.mayInspect(owner.REACT, "sample.app", true, current + ":" + owner.LEGACY + "/" + component))
    }
}
