using System;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using Windows.Media.Core;
using Windows.Media.Streaming.Adaptive;
using Windows.Web.Http;
using Windows.Web.Http.Filters;
using Windows.Foundation;
using Windows.Storage.Streams;
using System.Runtime.InteropServices.WindowsRuntime;

namespace WatchingDot;
// An explicit filtering client is used from the initial manifest through every resource.
// No Windows HTTP cookie or auth forwarding; the existing strict BigMessages transport is the sole network path.
internal sealed class NativeHlsFilter: IHttpFilter {
    private readonly Func<Uri,CancellationToken,Task<(Uri Target,byte[] Bytes,string Mime)>> read;
    private readonly CancellationToken lifetime;
    internal NativeHlsFilter(Func<Uri,CancellationToken,Task<(Uri Target,byte[] Bytes,string Mime)>> read,CancellationToken lifetime){this.read=read;this.lifetime=lifetime;}
    public IAsyncOperationWithProgress<HttpResponseMessage,HttpProgress> SendRequestAsync(HttpRequestMessage request) =>
        AsyncInfo.Run<HttpResponseMessage,HttpProgress>(async (ct,progress)=>{
            using var linked=CancellationTokenSource.CreateLinkedTokenSource(ct,lifetime);
            if(request.Method!=HttpMethod.Get)throw new InvalidDataException();
            var r=await read(request.RequestUri,linked.Token).ConfigureAwait(false);
            var response=new HttpResponseMessage(HttpStatusCode.Ok){RequestMessage=request,Content=new HttpBufferContent(r.Bytes.AsBuffer())};
            response.Content.Headers.ContentType=new Windows.Web.Http.Headers.HttpMediaTypeHeaderValue(r.Mime);
            return response;
        });
    public void Dispose(){}
}
internal sealed class NativeHlsPlayer:IDisposable {
    private readonly HttpClient client;
    private readonly AdaptiveMediaSource adaptive;
    internal MediaSource Source{get;}
    private NativeHlsPlayer(HttpClient client,AdaptiveMediaSource adaptive){this.client=client;this.adaptive=adaptive;Source=MediaSource.CreateFromAdaptiveMediaSource(adaptive);}
    internal static async Task<NativeHlsPlayer> Open(BigMessages reader,bool camera,CancellationToken ct){
        var initial=await reader.OpenNativeHls(camera,ct);
        return await OpenFrom(initial,reader.ReadNativeHls,ct);
    }
    internal static async Task<NativeHlsPlayer> OpenFrom((Uri Target,byte[] Bytes,string Mime) initial,Func<Uri,CancellationToken,Task<(Uri Target,byte[] Bytes,string Mime)>> read,CancellationToken ct){
        var http=new HttpClient(new NativeHlsFilter(read,ct));
        try{
            using var stream=new MemoryStream(initial.Bytes,false);
            using var input=stream.AsInputStream();
            var result=await AdaptiveMediaSource.CreateFromStreamAsync(input,initial.Target,initial.Mime,http).AsTask(ct);
            if(result.Status!=AdaptiveMediaSourceCreationStatus.Success||result.MediaSource==null)throw new InvalidDataException("Native HLS unavailable");
            return new(http,result.MediaSource);
        }catch{http.Dispose();throw;}
    }
    public void Dispose(){Source.Dispose();client.Dispose();}
}

