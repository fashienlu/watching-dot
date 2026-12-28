package dev.watchingdot.wd_android

import org.junit.Assert.*
import org.junit.Test

class ChatTest {
    @Test fun noticeSourceTypeStateAndRange() {
        val a=Message(5,false,"sample body",false,1700000000,true,"Sample App","headline","Live Update","发布")
        val filtered=HistoryFilter("head",a.localDay(),a.localDay(),"通知","SAMPLE","发布","Live Update")
        assertTrue(filtered.accepts(a))
        assertFalse(filtered.accepts(a.copy(sourceApp="Other")))
        assertFalse(filtered.accepts(a.copy(noticeState="移除")))
        assertFalse(filtered.accepts(a.copy(noticeType="普通通知")))
        assertFalse(filtered.accepts(a.copy(at=0)))
        assertFalse(filtered.copy(throughDay="2000-01-01").accepts(a))
        assertFalse(filtered.copy(fromDay="2099-01-01").accepts(a))
        assertTrue(HistoryFilter(kind="附件",source="irrelevant").accepts(a.copy(file=true,notification=false)))
        assertEquals("Live Update",bigNoticeType("live"))
        assertEquals("进度通知",bigNoticeType("progress"))
        assertEquals("未知",bigNoticeType("invalid"))
    }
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
    @Test fun unreadPairOrFailedHistoryDoesNotDisableLocalPowerControl() {
        val unknown=Snapshot(powered=true,paired=null,pairReadFailed=true)
        assertTrue(unknown.masterSwitchEnabled(false)); assertFalse(unknown.masterSwitchEnabled(true))
        assertFalse(unknown.allows("events:read"))
        val previous=Snapshot(powered=true,paired=true,scopes=setOf("events:read"),messages=listOf(Message(1,false,"synthetic",false)))
        val fresh=Snapshot(powered=true,paired=true,scopes=setOf("events:read"))
        val failed=fresh.withHistory(previous,null)
        assertTrue(failed.historyReadFailed);assertEquals(previous.messages,failed.messages)
        assertTrue(failed.masterSwitchEnabled(false));assertTrue(failed.allows("events:read"))
        val revoked=fresh.copy(scopes=emptySet()).withHistory(previous,null)
        assertTrue(revoked.messages.isEmpty());assertFalse(revoked.allows("events:read"))
        assertTrue(unknown.withHistory(previous,null).messages.isEmpty())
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
