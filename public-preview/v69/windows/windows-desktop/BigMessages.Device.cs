using System;
using System.IO;
using System.Linq;
using System.Collections.Generic;
using System.Net.Http;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
namespace WatchingDot;
internal sealed partial class BigMessages
{
    private static bool DevicePath(string path,bool post){
        var p=path.Split('?')[0].Split('/');
        if(p.Length<3||p[0]!="api")return false;
        if(p[1]=="device-files"&&p.Length==4&&p[2] is "flip" or "tv" or "zte")return post?p[3]=="upload":p[3] is "status" or "list" or "download";
        if(p[1] is not ("flip" or "tv" or "zte"))return false;
        if(p.Length==3)return post?p[2] is "reconnect" or "diagnostics":p[2]=="status";
        if(p.Length!=4)return false;
        if(p[1]=="flip"&&p[2]=="virtual")return post?p[3] is "check" or "start" or "close":p[3] is "state" or "frame";
        if((p[1]=="flip"&&p[2]=="primary")||(p[1]!="flip"&&p[2]=="remote"))return post?p[3] is "enable" or "close":p[3]=="frame";
        return false;
    }
    private async Task<byte[]> DeviceCall(string path,Dictionary<string,string>? form,byte[]? file,int max,string media,CancellationToken ct){
        bool post=form!=null||file!=null;
        if(!DevicePath(path,post)||max>16*1024*1024||path.Length>4096)throw new ArgumentException();
        using var budget=CancellationTokenSource.CreateLinkedTokenSource(ct);budget.CancelAfter(TimeSpan.FromSeconds(path.Contains("/virtual/check")?48:35));var token=budget.Token;
        await serial.WaitAsync(token);
        try{
            using var init=await client.GetAsync("wd",HttpCompletionOption.ResponseHeadersRead,token);init.EnsureSuccessStatusCode();
            using var req=new HttpRequestMessage(post?HttpMethod.Post:HttpMethod.Get,new Uri(Origin,path));
            req.Headers.CacheControl=new(){NoStore=true};
            if(post){
                var csrf=jar.GetCookies(Origin)["__Host-wd-rust-form"]?.Value;
                if(csrf==null||!System.Text.RegularExpressions.Regex.IsMatch(csrf,@"\A[A-Za-z0-9_-]{43}\z"))throw new UnauthorizedAccessException();
                req.Headers.Add("Origin",Origin.GetLeftPart(UriPartial.Authority));
                if(file!=null){if(file.Length>16*1024*1024)throw new IOException();req.Headers.Add("X-Console-Form",csrf);req.Content=new ByteArrayContent(file);req.Content.Headers.ContentType=new("application/octet-stream");}
                else req.Content=new FormUrlEncodedContent(form!.Append(new KeyValuePair<string,string>("form_token",csrf)));
            }
            using var r=await client.SendAsync(req,HttpCompletionOption.ResponseHeadersRead,token);r.EnsureSuccessStatusCode();
            if(r.Content.Headers.ContentType?.MediaType!=media||r.Content.Headers.ContentLength>max)throw new IOException();
            using var input=await r.Content.ReadAsStreamAsync(token);using var output=new MemoryStream();byte[] buffer=new byte[8192];int n;
            while((n=await input.ReadAsync(buffer.AsMemory(),token))>0){if(output.Length+n>max)throw new IOException();output.Write(buffer,0,n);}
            if(r.Content.Headers.ContentLength is long declared&&declared!=output.Length)throw new IOException();
            return output.ToArray();
        }finally{serial.Release();}
    }
    internal async Task<JsonElement> DeviceJson(string path,Dictionary<string,string>? form,CancellationToken ct,byte[]? file=null){
        var bytes=await DeviceCall(path,form,file,512*1024,"application/json",ct);using var doc=JsonDocument.Parse(bytes);return doc.RootElement.Clone();
    }
    internal Task<byte[]> DeviceFrame(string path,CancellationToken ct)=>DeviceCall(path,null,null,12*1024*1024,"image/png",ct);
    internal Task<byte[]> DeviceDownload(string path,CancellationToken ct)=>DeviceCall(path,null,null,16*1024*1024,"application/octet-stream",ct);
}

