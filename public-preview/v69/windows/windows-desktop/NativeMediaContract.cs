using System;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Collections.Generic;
using System.Threading;
using System.Threading.Tasks;

namespace WatchingDot;
internal record NativeClip(string Start,long Bytes,string? PlaybackId);
internal record NativeClipList(long Count,NativeClip[] Entries);
internal static class NativeMediaContract {
    internal const int Chunk=2*1024*1024;
    internal const string Archive="/api/services/obs-camera/native/archive";
    internal const string Camera="/api/services/obs-camera/native/live/";
    internal const string Desktop="/api/services/obs-desktop/live/";
    private static bool Match(string s,string pattern)=>Regex.IsMatch(s,@"\A(?:"+pattern+@")\z",RegexOptions.CultureInvariant);
    internal static Uri Authorize(Uri origin,Uri target) {
        if(origin.Scheme!="https"||origin.AbsolutePath!="/"||origin.Query.Length!=0||!target.IsAbsoluteUri||
           target.Scheme!="https"||!string.Equals(origin.IdnHost,target.IdnHost,StringComparison.OrdinalIgnoreCase)||
           target.Port!=origin.Port||target.UserInfo.Length!=0||target.Fragment.Length!=0)throw new InvalidDataException("Invalid media origin");
        // Reject encoded separators and noncanonical paths, including before URI normalization.
        if(target.OriginalString.Contains('%')||target.OriginalString.Contains('\\')||target.OriginalString.Contains("/../")||target.OriginalString.Contains("/./"))throw new InvalidDataException("Invalid media path");
        string p=target.AbsolutePath,q=target.Query;bool ok=false;
        if(p.StartsWith(Archive+"/",StringComparison.Ordinal))ok=q==""&&Match(p[(Archive.Length+1)..],"[0-9a-f]{64}");
        else if(p.StartsWith(Camera,StringComparison.Ordinal)) {
            string f=p[Camera.Length..];ok=Match(f,@"[a-zA-Z0-9_-]{1,110}\.(?:m3u8|mp4|m4s)")&&(q==""||f!="index.m3u8"&&Match(q,@"\?session=[a-zA-Z0-9_-]{10,100}"));
        }else if(p.StartsWith(Desktop,StringComparison.Ordinal)){
            string f=p[Desktop.Length..];ok=f=="index.m3u8"&&q==""||Match(q,@"\?session=[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")&&
            Match(f,@"(?:audio|video)[0-9]{1,2}_stream\.m3u8|[0-9a-f]{12}_(?:audio|video)[0-9]{1,2}_(?:init|seg[0-9]{1,10})\.mp4");
        }
        if(!ok)throw new InvalidDataException("Invalid media route");return target;
    }
    internal static NativeClipList ParseListing(JsonElement root) {
        long count=root.GetProperty("count").GetInt64();var all=root.GetProperty("entries");
        if(count<0||all.ValueKind!=JsonValueKind.Array||all.GetArrayLength()>240||all.GetArrayLength()>count)throw new InvalidDataException("Invalid archive list");
        var entries=new List<NativeClip>();foreach(var item in all.EnumerateArray()){
            string start=item.GetProperty("start").GetString()??"";long bytes=item.GetProperty("bytes").GetInt64();
            if(!DateTime.TryParseExact(start,"yyyy-MM-dd HH:mm:ss",System.Globalization.CultureInfo.InvariantCulture,System.Globalization.DateTimeStyles.None,out _)||bytes<1||bytes>(1L<<50))throw new InvalidDataException("Invalid clip metadata");
            string? id=item.TryGetProperty("playbackId",out var v)&&v.ValueKind==JsonValueKind.String?v.GetString():null;
            entries.Add(new(start,bytes,id!=null&&Match(id,"[0-9a-f]{64}")?id:null));
        }return new(count,entries.ToArray());
    }
    internal static int RangeCount(long pos,int requested,long total) {
        if(pos<0||total<1||requested<1||pos>=total)throw new InvalidDataException("Invalid range");
        return (int)Math.Min(Math.Min(requested,Chunk),total-pos);
    }
    internal static void VerifyRange(HttpResponseMessage r,long position,int requested,long total){
        var size=RangeCount(position,requested,total);var range=r.Content.Headers.ContentRange;
        if(r.StatusCode!=HttpStatusCode.PartialContent||r.Content.Headers.ContentType?.MediaType!="video/mp4"||
         r.Content.Headers.ContentLength!=size||range?.Unit!="bytes"||range.From!=position||range.To!=position+size-1||range.Length!=total)
            throw new InvalidDataException("Invalid media range response");
    }
    internal static async Task<byte[]> BoundedBody(HttpResponseMessage r,int limit,CancellationToken ct) {
        long? declared=r.Content.Headers.ContentLength;if(declared>limit||declared<0)throw new InvalidDataException("Media too large");
        using var stream=await r.Content.ReadAsStreamAsync(ct).ConfigureAwait(false);using var output=new MemoryStream(declared is long n?(int)n:0);
        var buf=new byte[65536];for(;;){int got=await stream.ReadAsync(buf.AsMemory(0,Math.Min(buf.Length,limit-(int)output.Length+1)),ct).ConfigureAwait(false);
        if(got==0)break;if(output.Length+got>limit)throw new InvalidDataException("Media too large");output.Write(buf,0,got);}
        if(declared is long len&&len!=output.Length)throw new InvalidDataException("Truncated response");
        return output.ToArray();
    }
}
// One bounded 2MiB read-ahead block, no complete recording or temporary file.
internal sealed class NativeArchiveStream:Stream {
    private readonly Func<long,int,CancellationToken,Task<byte[]>> read;
    private readonly long size;
    private readonly CancellationTokenSource lifetime;
    private readonly SemaphoreSlim serial=new(1);
    private long position,blockStart=-1; private byte[]? block;private bool closed;
    internal NativeArchiveStream(long size,Func<long,int,CancellationToken,Task<byte[]>> read,CancellationToken ct){
        if(size<1)throw new ArgumentOutOfRangeException(nameof(size));this.size=size;this.read=read;lifetime=CancellationTokenSource.CreateLinkedTokenSource(ct);
    }
    public override bool CanRead=>!closed; public override bool CanSeek=>!closed;public override bool CanWrite=>false;
    public override long Length=>size;public override long Position{get=>position;set=>Seek(value,SeekOrigin.Begin);}
    public override long Seek(long offset,SeekOrigin origin){
        ObjectDisposedException.ThrowIf(closed,this);
        serial.Wait(lifetime.Token);try{
            long p=checked(origin switch{SeekOrigin.Begin=>offset,SeekOrigin.Current=>position+offset,SeekOrigin.End=>size+offset,_=>throw new ArgumentException()});
            if(p<0||p>size)throw new IOException("Seek out of range");return position=p;
        }finally{serial.Release();}
    }
    public override int Read(byte[] buffer,int offset,int count)=>ReadAsync(buffer.AsMemory(offset,count),CancellationToken.None).AsTask().GetAwaiter().GetResult();
    public override Task<int> ReadAsync(byte[] buffer,int offset,int count,CancellationToken ct)=>ReadAsync(buffer.AsMemory(offset,count),ct).AsTask();
    public override async ValueTask<int> ReadAsync(Memory<byte> dest,CancellationToken ct=default) {
        ObjectDisposedException.ThrowIf(closed,this);using var linked=CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token,ct);
        await serial.WaitAsync(linked.Token).ConfigureAwait(false);try{
            if(position==size||dest.Length==0)return 0;
            if(block is null||position<blockStart||position>=blockStart+block.Length){
                long next=position/NativeMediaContract.Chunk*NativeMediaContract.Chunk;
                int expected=NativeMediaContract.RangeCount(next,NativeMediaContract.Chunk,size);
                var result=await read(next,expected,linked.Token).ConfigureAwait(false);
                if(result.Length!=expected)throw new InvalidDataException("Truncated archive range");
                block=result;blockStart=next;
            }
            int start=(int)(position-blockStart);int n=Math.Min(dest.Length,block.Length-start);
            block.AsMemory(start,n).CopyTo(dest);position+=n;return n;
        }finally{serial.Release();}
    }
    protected override void Dispose(bool disposing){if(disposing&&!closed){closed=true;lifetime.Cancel();}base.Dispose(disposing);}
    public override void Flush(){}public override void SetLength(long value)=>throw new NotSupportedException();
    public override void Write(byte[] buffer,int offset,int count)=>throw new NotSupportedException();
}


internal record NativeMediaState(bool Enabled,bool Active,string? ArchiveText) {
    internal static NativeMediaState Parse(JsonElement raw,bool camera){
        if(raw.ValueKind!=JsonValueKind.Object)throw new InvalidDataException();
        if(raw.TryGetProperty("stale",out var stale)&&stale.ValueKind==JsonValueKind.True)throw new InvalidDataException();
        bool active=raw.GetProperty(camera?"live":"active").GetBoolean(),enabled=raw.GetProperty("enabled").GetBoolean();
        // A recently disabled stream may still report an active transition. Preserve actual state.
        string? summary=null;
        if(raw.TryGetProperty("archive",out var a)&&a.ValueKind==JsonValueKind.Object&&a.TryGetProperty(camera?"phone":"desktop",out var d)&&d.ValueKind==JsonValueKind.Object){
            if(camera&&(!a.TryGetProperty("at",out var stamp)||!stamp.TryGetInt64(out var at)||DateTimeOffset.UtcNow.ToUnixTimeMilliseconds()-at>100_000))summary="信息已过期";
            else if(d.TryGetProperty("count",out var c)&&c.TryGetInt64(out var count)&&count>=0){
                summary=count==0?"暂无录像":count+" 段";
                if(d.TryGetProperty("bytes",out var b)&&b.TryGetInt64(out var bytes)&&bytes>=0)summary+=" · "+(bytes/1073741824d).ToString("F1")+" GiB";
                if(d.TryGetProperty("freeBytes",out var f)&&f.TryGetInt64(out var free)&&free>=0)summary+=" · 剩余 "+(free/1073741824d).ToString("F1")+" GiB";
            }
        }
        return new(enabled,active,summary);
    }
}

