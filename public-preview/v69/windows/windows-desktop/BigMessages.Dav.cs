using System;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Collections.Generic;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace WatchingDot;
internal sealed partial class BigMessages {
    private async Task<HttpResponseMessage> DavSend(string path,CancellationToken ct,FormUrlEncodedContent? body=null){
        using var req=new HttpRequestMessage(body==null?HttpMethod.Get:HttpMethod.Post,new Uri(Origin,path));
        req.Headers.Add("Origin",Origin.GetLeftPart(UriPartial.Authority));
        req.Headers.CacheControl=new(){NoCache=true,NoStore=true};
        req.Content=body;
        return await client.SendAsync(req,HttpCompletionOption.ResponseHeadersRead,ct);
    }
    private async Task DavBootstrap(CancellationToken ct){
        using var response=await client.GetAsync("wd",HttpCompletionOption.ResponseHeadersRead,ct);
        DavCheck(response);
    }
    private static void DavCheck(HttpResponseMessage r){
        if(r.IsSuccessStatusCode)return;
        string message=r.StatusCode switch{
            HttpStatusCode.Unauthorized=>"登录状态不可用。",
            HttpStatusCode.Forbidden=>"目录策略或登录校验拒绝操作。",
            HttpStatusCode.NotFound=>"当前后端未提供此操作或目录已不存在。",
            HttpStatusCode.Conflict=>"目录已登记、已暂停或当前状态冲突。",
            _=>"请求未确认（HTTP "+(int)r.StatusCode+"）。"
        };
        throw new InvalidOperationException(message);
    }
    private static async Task<JsonElement> DavJson(HttpResponseMessage r,CancellationToken ct){
        DavCheck(r);
        const int max=512*1024;
        if(r.Content.Headers.ContentType?.MediaType!="application/json"||r.Content.Headers.ContentLength>max)throw new JsonException();
        using var src=await r.Content.ReadAsStreamAsync(ct);using var dest=new MemoryStream();
        var block=new byte[8192];int n;
        while((n=await src.ReadAsync(block.AsMemory(),ct))!=0){if(dest.Length+n>max)throw new JsonException();dest.Write(block,0,n);}
        dest.Position=0;using var doc=await JsonDocument.ParseAsync(dest,new JsonDocumentOptions{MaxDepth=12},ct);
        return doc.RootElement.Clone();
    }
    internal async Task<DavSnapshot?> ReadDavAsync(CancellationToken ct){
        await serial.WaitAsync(ct);
        try{
            await DavBootstrap(ct);
            using var r=await DavSend(DavContract.Base,ct);
            if(r.StatusCode==HttpStatusCode.NotFound)return null;
            return DavContract.Snapshot(await DavJson(r,ct));
        }finally{serial.Release();}
    }
    internal async Task ChangeDavAsync(DavOp op,string input,CancellationToken ct){
        input=DavContract.ValidateInput(op,input);
        await serial.WaitAsync(ct);
        try{
            await DavBootstrap(ct);
            var token=jar.GetCookies(Origin)["__Host-wd-rust-form"]?.Value;
            if(token==null||!Regex.IsMatch(token,@"\A[A-Za-z0-9_-]{43}\z"))throw new InvalidOperationException("缺少操作校验。");
            using var content=new FormUrlEncodedContent(new Dictionary<string,string>{{"form_token",token},{op==DavOp.Register?"path":"id",input}});
            using var r=await DavSend(DavContract.OpPath(op),ct,content);
            DavContract.Receipt(await DavJson(r,ct),op,input);
        }finally{serial.Release();}
    }
    internal async Task<DavDirectory> BrowseDavAsync(string id,IReadOnlyList<string> parts,CancellationToken ct){
        string path=DavContract.EntryPath(id,parts,false);
        await serial.WaitAsync(ct);
        try{await DavBootstrap(ct);using var r=await DavSend(path,ct);return DavContract.Directory(await DavJson(r,ct),id,parts);}
        finally{serial.Release();}
    }
    // Only a user-chosen destination. Stage to a sibling temp file first; never truncate an existing file on network failure.
    internal async Task DownloadDavAsync(string id,IReadOnlyList<string> parts,long bytes,string userChosenFile,CancellationToken ct){
        string path=DavContract.EntryPath(id,parts,true);
        if(bytes<0||!Path.IsPathFullyQualified(userChosenFile))throw new InvalidOperationException("保存参数无效。");
        string folder=Path.GetDirectoryName(userChosenFile)??throw new InvalidOperationException();
        string tmp=Path.Combine(folder,".wd-download-"+Guid.NewGuid().ToString("N")+".tmp");
        bool created=false;
        await serial.WaitAsync(ct);
        try{
            await DavBootstrap(ct);
            using var r=await DavSend(path,ct);DavCheck(r);
            if(r.Content.Headers.ContentType?.MediaType!="application/octet-stream"||
               r.Content.Headers.ContentLength!=bytes||
               r.Content.Headers.ContentDisposition?.DispositionType!="attachment")
                throw new InvalidOperationException("文件长度或响应类型已变化，请重新浏览。");
            using var source=await r.Content.ReadAsStreamAsync(ct);
            await using(var output=new FileStream(tmp,FileMode.CreateNew,FileAccess.Write,FileShare.None,65536,true)){
                created=true;var block=new byte[65536];long total=0;int n;
                while((n=await source.ReadAsync(block.AsMemory(),ct))!=0){
                    if(n>bytes-total)throw new IOException("文件长度不符合目录记录。");
                    await output.WriteAsync(block.AsMemory(0,n),ct);total+=n;
                }
                if(total!=bytes)throw new IOException("文件未完整下载。");
                await output.FlushAsync(ct);
            }
            ct.ThrowIfCancellationRequested();
            File.Move(tmp,userChosenFile,true);created=false;
        }finally{if(created){try{File.Delete(tmp);}catch(IOException){}catch(UnauthorizedAccessException){}}serial.Release();}
    }
}

