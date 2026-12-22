using System;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace WatchingDot;

internal record Payload(string kind,string sid,int rev,string op,long issued,string title,string body,bool silent,int progress,string picture);

internal static class DesktopNotices
{
    internal static async Task<string> Deliver(DesktopSession session,Payload p,CancellationToken ct)
    {
        var peer=session.MessagePeer??"";
        if(!Regex.IsMatch(peer,@"\A[a-f0-9]{32}\z")||!Regex.IsMatch(p.sid,@"\A[a-f0-9]{32}\z"))
            throw new InvalidOperationException("Missing current paired device");
        var token=p.sid+"."+p.rev;
        ct.ThrowIfCancellationRequested();
        var sent=await session.MessageAsync(new {op="notice-send",peer,token,command=p},ct);
        if(!sent.Ok||sent.Cursor<1)throw new InvalidOperationException("Notice not accepted");
        var cursor=sent.Cursor;
        var polls=0;
        while(true){
            await Task.Delay(polls++<6 ? 200 : 650,ct);
            var page=await session.MessageAsync(new {op="notice-receipt",peer,token,after=cursor},ct);
            if(!page.Ok||page.Cursor<cursor)throw new InvalidOperationException("Receipt unavailable");
            var previous=cursor;
            cursor=page.Cursor;
            if(page.Ack is not JsonElement e)continue;
            var seq=e.GetProperty("seq").GetInt64();
            if(seq<=previous||seq>cursor||e.GetProperty("source").GetString()!=peer||e.GetProperty("target").GetString()!="big"||
                e.GetProperty("kind").GetString()!="text"||e.GetProperty("id").GetString()!="wdack."+token)throw new InvalidOperationException();
            var raw=e.GetProperty("body").GetString()!;
            if(!raw.StartsWith("WDA1 ",StringComparison.Ordinal))throw new InvalidOperationException();
            using var ack=JsonDocument.Parse(raw.Substring(5));
            var a=ack.RootElement;
            var at=a.GetProperty("at").GetInt64();
            var now=DateTimeOffset.UtcNow.ToUnixTimeSeconds();
            var recorded=e.GetProperty("at").GetInt64();
            if(p.issued<now-25||p.issued>now+3||recorded<p.issued-3||recorded>now+3||recorded>p.issued+25)
                throw new InvalidOperationException("Notice receipt outside command lifetime");
            if((session.Direct && a.GetProperty("eventSeq").GetInt64()!=sent.Cursor)||a.GetProperty("token").GetString()!=token||a.GetProperty("op").GetString()!=p.op||at<p.issued-3||at>now+3||now-at>20)
                throw new InvalidOperationException("Stale or mismatched acknowledgement");
            var status=a.GetProperty("status").GetString();
            if(p.op is "end" or "fail" or "cancel"){
                if(status=="removed")return "已撤销";
            }else if(p.kind is "qa" or "live"){
                if(status=="promoted")return "已提升";
                if(status is "ongoing" or "ongoing-denied" or "ongoing-ineligible")return "常驻回退 · 允许提升 "+(a.GetProperty("allowed").GetBoolean()?"是":"否");
            }else if(status=="posted")return "已发布";
            throw new InvalidOperationException("Device did not confirm requested state");
        }
    }
}
