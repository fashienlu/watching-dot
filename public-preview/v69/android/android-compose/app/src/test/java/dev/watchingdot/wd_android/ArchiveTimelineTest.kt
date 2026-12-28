package dev.watchingdot.wd_android
import org.junit.Test
import org.junit.Assert.*
class ArchiveTimelineTest {
 private fun e(s:String,id:String?="a".repeat(64))=ArchiveEntry(s,1,id)
 @Test fun validatesActualDatesAndSlots(){assertEquals(47,ArchiveTimeline.parseStart("2024-02-29 23:59:59")!!.slot);assertNull(ArchiveTimeline.parseStart("2026-02-29 00:00:00"));assertNull(ArchiveTimeline.parseStart("2026-12-28 24:00:00"));assertEquals("24:00",ArchiveTimeline.label(48))}
 @Test fun multipleFilesAndNoInventedIds(){val rows=listOf(e("2026-12-28 01:30:00"),e("2026-12-28 01:45:00",null),e("2026-12-28 02:00:00"));val day=ArchiveTimeline.day(3,rows,"2026-12-28");assertEquals(48,day.slots.size);assertEquals(2,day.slots[3].entries.size);assertEquals(1,day.slots[3].playable);assertEquals(3,ArchiveTimeline.range(day.rows,3,5).size);assertTrue(ArchiveTimeline.range(day.rows,4,4).isEmpty())}
 @Test fun partialCutoffAndIntermediateDate(){val rows=listOf(e("2026-12-28 10:20:00"),e("2026-12-26 05:01:00"));assertEquals(10,ArchiveTimeline.day(250,rows,"2026-12-26").slots.count{it.unknown});assertEquals(0,ArchiveTimeline.day(250,rows,"2026-12-27").slots.count{it.unknown});assertEquals(48,ArchiveTimeline.day(250,rows,"2026-12-25").slots.count{it.unknown});assertTrue(ArchiveTimeline.day(2,emptyList(),"2026-12-28").incomplete)}
}
