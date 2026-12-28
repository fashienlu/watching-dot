using System;
using System.Globalization;
using System.Linq;
namespace WatchingDot;
internal sealed record ArchiveSlot(int Index,NativeClip[] Entries,bool Unknown){
    internal int Playable=>Entries.Count(x=>x.PlaybackId!=null);
}
internal sealed record ArchiveDay(NativeClip[] Entries,ArchiveSlot[] Slots,bool Incomplete);
internal static class ArchiveTimeline {
    internal static DateTime? Parse(string value)=>DateTime.TryParseExact(value,"yyyy-MM-dd HH:mm:ss",CultureInfo.InvariantCulture,DateTimeStyles.None,out var t)?t:null;
    internal static bool TryDate(string value,out DateTime date)=>DateTime.TryParseExact(value,"yyyy-MM-dd",CultureInfo.InvariantCulture,DateTimeStyles.None,out date);
    internal static DateTime[] Dates(NativeClip[] entries)=>entries.Select(x=>Parse(x.Start)?.Date).Where(d=>d.HasValue).Select(d=>d!.Value).Distinct().OrderByDescending(d=>d).ToArray();
    internal static string Label(int slot){
        if(slot<0||slot>48)throw new ArgumentOutOfRangeException(nameof(slot));
        return FormattableString.Invariant($"{slot/2:00}:{slot%2*30:00}");
    }
    internal static int Slot(DateTime time)=>time.Hour*2+time.Minute/30;
    internal static ArchiveDay Day(long count,NativeClip[] entries,DateTime date){
        var dates=Dates(entries);
        var rows=entries.Where(x=>Parse(x.Start)?.Date==date.Date).OrderByDescending(x=>x.Start,StringComparer.Ordinal).ToArray();
        bool incomplete=count>entries.Length&&(dates.Length==0||date.Date<=dates[^1]);
        int cutoff=dates.Length>0&&date.Date==dates[^1]&&rows.Length>0?Slot(Parse(rows[^1].Start)!.Value):48;
        var slots=Enumerable.Range(0,48).Select(i=>{
            var items=rows.Where(x=>Slot(Parse(x.Start)!.Value)==i).ToArray();
            return new ArchiveSlot(i,items,items.Length==0&&incomplete&&i<cutoff);
        }).ToArray();
        return new ArchiveDay(rows,slots,incomplete);
    }
    internal static NativeClip[] Range(ArchiveDay day,int from,int until)=>
        from>=0&&until<=48&&from<until?day.Slots.Skip(from).Take(until-from).Reverse().SelectMany(x=>x.Entries).ToArray():Array.Empty<NativeClip>();
}
