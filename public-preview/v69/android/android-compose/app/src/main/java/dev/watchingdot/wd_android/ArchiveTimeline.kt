package dev.watchingdot.wd_android

internal data class ArchiveEntry(val start:String,val bytes:Long,val playbackId:String?)
internal data class ArchiveStart(val date:String,val slot:Int)
internal data class ArchiveSlot(val index:Int,val entries:List<ArchiveEntry>,val unknown:Boolean) {
    val playable:Int get()=entries.count{it.playbackId!=null}
}
internal data class ArchiveDay(val rows:List<ArchiveEntry>,val slots:List<ArchiveSlot>,val incomplete:Boolean)
internal object ArchiveTimeline {
    private val pattern=Regex("""^(\d{4})-(\d{2})-(\d{2}) (\d{2}):(\d{2}):(\d{2})$""")
    fun parseStart(value:String):ArchiveStart? {
        val m=pattern.matchEntire(value)?:return null
        val parts=(1..6).map{m.groupValues[it].toInt()}
        val y=parts[0];val month=parts[1];val d=parts[2];val h=parts[3];val min=parts[4];val s=parts[5]
        val leap=y%4==0&&(y%100!=0||y%400==0)
        val days=listOf(31,if(leap)29 else 28,31,30,31,30,31,31,30,31,30,31)
        if(y<1||month !in 1..12||d !in 1..days[month-1]||h !in 0..23||min !in 0..59||s !in 0..59)return null
        return ArchiveStart(value.take(10),h*2+min/30)
    }
    fun validDate(value:String)=parseStart("$value 00:00:00")!=null
    fun dates(entries:List<ArchiveEntry>)=entries.mapNotNull{parseStart(it.start)?.date}.distinct().sortedDescending()
    fun label(slot:Int):String {require(slot in 0..48);return "%02d:%02d".format(java.util.Locale.ROOT,slot/2,(slot%2)*30)}
    fun day(total:Int,entries:List<ArchiveEntry>,date:String):ArchiveDay {
        val rows=entries.filter{parseStart(it.start)?.date==date}.sortedByDescending{it.start}
        val oldest=dates(entries).lastOrNull()
        val incomplete=total>entries.size&&(oldest==null||date<=oldest)
        val cutoff=if(oldest==date&&rows.isNotEmpty())parseStart(rows.last().start)!!.slot else 48
        val slots=(0..47).map{i->val list=rows.filter{parseStart(it.start)?.slot==i};ArchiveSlot(i,list,list.isEmpty()&&incomplete&&i<cutoff)}
        return ArchiveDay(rows,slots,incomplete)
    }
    fun range(rows:List<ArchiveEntry>,from:Int,to:Int):List<ArchiveEntry> {
        if(from<0||to>48||from>=to)return emptyList()
        return rows.filter{parseStart(it.start)?.slot?.let{s->s>=from&&s<to}==true}
    }
}
