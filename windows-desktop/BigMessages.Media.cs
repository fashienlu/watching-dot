using System;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace WatchingDot;
internal sealed partial class BigMessages {
    internal async Task<NativeClipList> ReadNativeClips(CancellationToken ct) {
        await serial.WaitAsync(ct).ConfigureAwait(false);
        try {
            await DavBootstrap(ct).ConfigureAwait(false);
            using var response=await DavSend(NativeMediaContract.Archive,ct).ConfigureAwait(false);
            DavCheck(response);
            if(response.Content.Headers.ContentType?.MediaType!="application/json")throw new InvalidDataException();
            var bytes=await NativeMediaContract.BoundedBody(response,512*1024,ct).ConfigureAwait(false);
            using var doc=JsonDocument.Parse(bytes);return NativeMediaContract.ParseListing(doc.RootElement);
        }finally{serial.Release();}
    }
    internal async Task<NativeArchiveStream> OpenNativeClip(NativeClip clip,CancellationToken ct){
        if(clip.PlaybackId is null)throw new InvalidDataException("Unavailable clip");
        Uri uri=NativeMediaContract.Authorize(Origin,new Uri(Origin,NativeMediaContract.Archive+"/"+clip.PlaybackId));
        await serial.WaitAsync(ct).ConfigureAwait(false);
        try {
            await DavBootstrap(ct).ConfigureAwait(false);
            using var request=new HttpRequestMessage(HttpMethod.Head,uri);
            request.Headers.CacheControl=new(){NoStore=true,NoCache=true};
            using var response=await client.SendAsync(request,HttpCompletionOption.ResponseHeadersRead,ct).ConfigureAwait(false);
            DavCheck(response);
            if(response.Content.Headers.ContentLength!=clip.Bytes||response.Content.Headers.ContentType?.MediaType!="video/mp4")throw new InvalidDataException("Clip changed");
        }finally{serial.Release();}
        return new NativeArchiveStream(clip.Bytes,async (position,count,stop)=>{
            await serial.WaitAsync(stop).ConfigureAwait(false);try{
                using var request=new HttpRequestMessage(HttpMethod.Get,uri);
                request.Headers.CacheControl=new(){NoStore=true,NoCache=true};
                request.Headers.Range=new RangeHeaderValue(position,position+count-1);
                using var response=await client.SendAsync(request,HttpCompletionOption.ResponseHeadersRead,stop).ConfigureAwait(false);
                NativeMediaContract.VerifyRange(response,position,count,clip.Bytes);
                return await NativeMediaContract.BoundedBody(response,count,stop).ConfigureAwait(false);
            }finally{serial.Release();}
        },ct);
    }
    internal async Task<(Uri Target,byte[] Bytes,string Mime)> ReadNativeHls(Uri uri,CancellationToken ct) {
        uri=NativeMediaContract.Authorize(Origin,uri);
        if(!uri.AbsolutePath.StartsWith(NativeMediaContract.Camera,StringComparison.Ordinal)&&!uri.AbsolutePath.StartsWith(NativeMediaContract.Desktop,StringComparison.Ordinal))throw new InvalidDataException();
        bool list=uri.AbsolutePath.EndsWith(".m3u8",StringComparison.Ordinal);
        await serial.WaitAsync(ct).ConfigureAwait(false);try{
            using var request=new HttpRequestMessage(HttpMethod.Get,uri);
            request.Headers.CacheControl=new(){NoStore=true,NoCache=true};
            using var response=await client.SendAsync(request,HttpCompletionOption.ResponseHeadersRead,ct).ConfigureAwait(false);
            if(response.StatusCode!=HttpStatusCode.OK)throw new InvalidDataException();
            var mime=response.Content.Headers.ContentType?.MediaType;
            if(list?mime!="application/vnd.apple.mpegurl":mime is not("video/mp4" or "video/iso.segment"))throw new InvalidDataException("Invalid media type");
            var bytes=await NativeMediaContract.BoundedBody(response,list?384*1024:8*1024*1024,ct).ConfigureAwait(false);
            return (uri,bytes,mime!);
        }finally{serial.Release();}
    }
    internal async Task<(Uri Target,byte[] Bytes,string Mime)> OpenNativeHls(bool camera,CancellationToken ct){
        await serial.WaitAsync(ct).ConfigureAwait(false);
        try{await DavBootstrap(ct).ConfigureAwait(false);}finally{serial.Release();}
        return await ReadNativeHls(new Uri(Origin,(camera?NativeMediaContract.Camera:NativeMediaContract.Desktop)+"index.m3u8"),ct).ConfigureAwait(false);
    }
    internal async Task<NativeMediaState> ReadNativeMediaState(bool camera,CancellationToken ct) {
        await serial.WaitAsync(ct).ConfigureAwait(false);try{
            await DavBootstrap(ct).ConfigureAwait(false);
            using var response=await DavSend(camera?"/api/services/obs-camera/native/status":"/api/services/obs-desktop/live/status",ct).ConfigureAwait(false);
            return NativeMediaState.Parse(await DavJson(response,ct).ConfigureAwait(false),camera);
        }finally{serial.Release();}
    }
    internal async Task ChangeDesktopLive(bool enabled,CancellationToken ct){
        await serial.WaitAsync(ct).ConfigureAwait(false);try{
            await DavBootstrap(ct).ConfigureAwait(false);
            using(var fresh=await DavSend("/api/services/obs-desktop/live/status",ct).ConfigureAwait(false)){
                var actual=NativeMediaState.Parse(await DavJson(fresh,ct).ConfigureAwait(false),false);
                if(actual.Enabled==enabled)throw new InvalidOperationException("State changed");
            }
            var token=jar.GetCookies(Origin)["__Host-wd-rust-form"]?.Value;
            if(token==null||!System.Text.RegularExpressions.Regex.IsMatch(token,@"\A[A-Za-z0-9_-]{43}\z"))throw new InvalidDataException();
            using var fields=new FormUrlEncodedContent(new System.Collections.Generic.Dictionary<string,string>{{"form_token",token},{"mode",enabled?"on":"off"}});
            using var r=await DavSend("/api/services/obs-desktop/live/control",ct,fields).ConfigureAwait(false);
            if(r.StatusCode!=HttpStatusCode.Accepted)throw new InvalidDataException("Not accepted");
            if((await DavJson(r,ct).ConfigureAwait(false)).GetProperty("enabled").GetBoolean()!=enabled)throw new InvalidDataException("Unexpected receipt");
        }finally{serial.Release();}
    }

}
