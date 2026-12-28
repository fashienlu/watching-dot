using System;
using System.Collections.Generic;
using System.Linq;
namespace WatchingDot;

// User-facing projection; mirror Web service-cards.ts, verified against its executable fixture.
internal sealed record ServiceCard(Service Service, Service[] Mounts, Service? Relay, Service[] Children);
internal static class ServiceCatalog
{
    private static readonly HashSet<string> Hidden = new(new[]{"ssh","sshd","tailscale","easytier","piulink","qlink"}, StringComparer.Ordinal);
    private static readonly HashSet<string> ClipboardIds = new(new[]{"clipboard","clipboard-sync","wd-clipboard","wd-clipboard-sync","clipboard-agent","auto-clipboard"}, StringComparer.OrdinalIgnoreCase);
    private static readonly HashSet<string> ClipboardNames = new(new[]{"剪贴板同步","剪切板同步","剪貼簿同步","clipboard sync","clipboard synchronization"}, StringComparer.OrdinalIgnoreCase);
    private static bool IsMount(Service s)=>s.Id is "webdav-c" or "webdav-d";
    private static bool IsClipboard(Service s)=>ClipboardIds.Contains(s.Id.Trim().Replace('_','-'))||ClipboardNames.Contains(s.Name.Trim());
    internal static bool Running(Service s)=>s.Status is "healthy" or "running";
    internal static bool Idle(Service s)=>s.Status is "stopped" or "disabled" or "inactive";
    internal static string State(Service s)=>Running(s)?"运行中":Idle(s)?"未运行":"异常";
    internal static ServiceCard[] Cards(IEnumerable<Service> rows)
    {
        var visible=rows.Where(s=>!Hidden.Contains(s.Id)&&!IsClipboard(s)).ToArray();
        var mounts=visible.Where(IsMount).ToArray();
        var relay=visible.FirstOrDefault(s=>s.Id=="relay");
        var others=visible.Where(s=>!IsMount(s)&&s.Id is not "webdav" and not "relay").ToArray();
        var hasDesktop=others.Any(s=>s.Id=="obs-desktop");
        var cards=others.Where(s=>!hasDesktop||s.Id!="obs-notifier").Select(s=>new ServiceCard(
            s.Id=="receiver"?s with {Name="Flip2 推送"}:s, Array.Empty<Service>(),s.Id=="obs-camera"?relay:null,
            s.Id=="obs-desktop"?others.Where(c=>c.Id=="obs-notifier"&&c.ParentId=="obs-desktop").Select(c=>c with{Name="OBS Notifier"}).ToArray():Array.Empty<Service>())).ToList();
        if(mounts.Length>0){
            var status=mounts.Any(s=>!Running(s)&&!Idle(s))?"degraded":mounts.Any(Running)?"healthy":"stopped";
            cards.Insert(0,new ServiceCard(visible.FirstOrDefault(s=>s.Id=="webdav")??new Service("webdav","WebDAV",status,"",null),mounts,null,Array.Empty<Service>()));
        }
        return cards.ToArray();
    }
    internal static bool Allowed(Snapshot snap,Service service,string action,long now)
    {
        if(now-snap.At>=20000||snap.At-now>=5000||!snap.Controls.Contains(service.Id)||service.ControlPending) return false;
        var row=snap.Services.FirstOrDefault(s=>s.Id==service.Id);
        if(row==null||row.ControlPending) return false;
        if(action=="start"?!Idle(row):action is "stop" or "restart"?!Running(row):true) return false;
        var parent=row.Id=="relay"?"obs-camera":row.ParentId;
        return action=="stop"||parent==null||(row.Id=="obs-notifier"&&action=="start")||snap.Services.Any(s=>s.Id==parent&&s.Status=="healthy");
    }
}