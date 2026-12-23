using System;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using WatchingDot;
int pass=0;
void Check(bool value,string name){if(!value)throw new Exception(name);pass++;Console.WriteLine("PASS "+name);}
void Reject(Action step,string name){try{step();}catch(InvalidDataException){Check(true,name);return;}throw new Exception("Accepted "+name);}
var origin=new Uri("https://127.0.0.1:19447/");
var id=new string('a',64);Uri Target(string path)=>new(origin,path);
Check(NativeMediaContract.Authorize(origin,Target(NativeMediaContract.Archive+"/"+id)).AbsolutePath.EndsWith(id),"archive route");
Check(NativeMediaContract.Authorize(origin,Target(NativeMediaContract.Desktop+"index.m3u8")).AbsolutePath.EndsWith(".m3u8"),"desktop HLS");
Check(NativeMediaContract.Authorize(origin,Target(NativeMediaContract.Camera+"segment.m4s?session=abcdefghijkl")).Query.Length>0,"camera segment");
foreach(var p in new[]{"https://example.com"+NativeMediaContract.Archive+"/"+id,"https://127.0.0.1:19448"+NativeMediaContract.Archive+"/"+id,NativeMediaContract.Archive+"/"+id+"?token=x",NativeMediaContract.Camera+"../private.mp4",NativeMediaContract.Camera+"%2findex.m3u8","/api/admin/config",NativeMediaContract.Desktop+"xxx.mp4?session=1",NativeMediaContract.Camera+"index.m3u8?session=abcdefghijkl"})Reject(()=>NativeMediaContract.Authorize(origin,Target(p)),"reject "+p);
using(var doc=JsonDocument.Parse("""{"count":2,"entries":[{"start":"2026-12-23 21:00:00","bytes":3000000,"playbackId":"bad"}]}""")){var r=NativeMediaContract.ParseListing(doc.RootElement);Check(r.Count==2&&r.Entries[0].PlaybackId==null,"invalid ID not playable");}
Check(NativeMediaContract.RangeCount(2097152,2097152,3000000)==902848,"last segment bound");
using(var response=new HttpResponseMessage(HttpStatusCode.PartialContent){Content=new ByteArrayContent(new byte[10])}){
response.Content.Headers.ContentType=new("video/mp4");response.Content.Headers.ContentRange=new(5,14,100);
NativeMediaContract.VerifyRange(response,5,10,100);Check(true,"range verified");Reject(()=>NativeMediaContract.VerifyRange(response,5,10,101),"total changed");Reject(()=>NativeMediaContract.VerifyRange(response,4,10,100),"offset changed");
}
int requests=0;const int total=3000000;using var stream=new NativeArchiveStream(total,(pos,count,ct)=>{requests++;return Task.FromResult(Enumerable.Range(0,count).Select(i=>(byte)((pos+i)%251)).ToArray());},CancellationToken.None);
var dest=new byte[64];Check(await stream.ReadAsync(dest)==64&&dest[63]==63,"read");stream.Seek(1024,SeekOrigin.Begin);Check(await stream.ReadAsync(dest)==64&&requests==1&&dest[0]==1024%251,"cache seek");stream.Seek(2097150,SeekOrigin.Begin);Check(await stream.ReadAsync(dest)==2&&await stream.ReadAsync(dest)==64&&requests==2,"block boundary");stream.Seek(-5,SeekOrigin.End);Check(await stream.ReadAsync(dest)==5&&await stream.ReadAsync(dest)==0,"EOF");stream.Dispose();
try{await stream.ReadAsync(dest);throw new Exception("dispose");}catch(ObjectDisposedException){Check(true,"dispose stops reads");}
using(var response=new HttpResponseMessage(HttpStatusCode.OK){Content=new ByteArrayContent(new byte[16])}){try{await NativeMediaContract.BoundedBody(response,15,CancellationToken.None);throw new Exception("bound");}catch(InvalidDataException){Check(true,"body bound");}}
using(var status=JsonDocument.Parse("""{"enabled":true,"active":true,"archive":{"desktop":{"count":4,"bytes":2147483648}}}""")){var state=NativeMediaState.Parse(status.RootElement,false);Check(state.Active&&state.Enabled&&state.ArchiveText!.Contains("4"),"desktop status");}
using(var status=JsonDocument.Parse("""{"enabled":false,"active":true}""")){var state=NativeMediaState.Parse(status.RootElement,false);Check(state.Active&&!state.Enabled,"active shutdown transition");}
using(var status=JsonDocument.Parse("""{"enabled":true,"live":false,"stale":true}"""))Reject(()=>NativeMediaState.Parse(status.RootElement,true),"reject stale status");
using(var status=JsonDocument.Parse("""{"enabled":true,"live":false,"archive":{"at":1000,"phone":{"count":4}}}""")){var state=NativeMediaState.Parse(status.RootElement,true);Check(!state.Active&&state.ArchiveText!=null,"camera archive freshness");}
Console.WriteLine("TOTAL "+pass);

