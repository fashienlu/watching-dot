using System;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace WatchingDot;
internal sealed partial class BigMessages
{
    internal async Task<JsonElement> ReadResourceAsync(bool history,int metric,int minutes,CancellationToken ct)
    {
        if(metric<0||metric>=NativeResources.Metrics.Length||minutes is not(15 or 60))throw new ArgumentOutOfRangeException();
        var path=history?$"api/resources/history?metric={NativeResources.Metrics[metric]}&minutes={minutes}":"api/resources/current";
        using var budget=CancellationTokenSource.CreateLinkedTokenSource(ct);
        budget.CancelAfter(TimeSpan.FromMilliseconds(6500));
        var token=budget.Token;
        await serial.WaitAsync(token);
        try {
            using var initial=await client.GetAsync(path,HttpCompletionOption.ResponseHeadersRead,token);
            if(initial.StatusCode is not(HttpStatusCode.Unauthorized or HttpStatusCode.Forbidden))return await Parse(initial,token);
            // Same origin/session bootstrap as existing Connect, no Flip pairing requirement.
            using var bootstrap=await client.GetAsync("wd",HttpCompletionOption.ResponseHeadersRead,token);
            bootstrap.EnsureSuccessStatusCode();
            using var retry=await client.GetAsync(path,HttpCompletionOption.ResponseHeadersRead,token);
            return await Parse(retry,token);
        } finally {serial.Release();}
    }
    private static async Task<JsonElement> Parse(HttpResponseMessage response,CancellationToken ct){
        response.EnsureSuccessStatusCode();
        if(response.Content.Headers.ContentType?.MediaType!="application/json")throw new JsonException();
        const int max=512*1024;
        if(response.Content.Headers.ContentLength>max)throw new JsonException();
        using var stream=await response.Content.ReadAsStreamAsync(ct);
        using var buffer=new MemoryStream();
        var block=new byte[8192];
        int n;
        while((n=await stream.ReadAsync(block.AsMemory(),ct))!=0){
            if(buffer.Length+n>max)throw new JsonException();
            buffer.Write(block,0,n);
        }
        buffer.Position=0;
        using var json=await JsonDocument.ParseAsync(buffer,new JsonDocumentOptions{MaxDepth=12},ct);
        return json.RootElement.Clone();
    }
}
