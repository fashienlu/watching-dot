using System;
using System.Net.Http;
using System.Net.Http.Json;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
namespace WatchingDot;
internal sealed partial class BigMessages
{
    internal async Task<bool> BannerPreference(bool? enabled,CancellationToken ct){
        await serial.WaitAsync(ct);
        try{
            using var init=await client.GetAsync("wd",HttpCompletionOption.ResponseHeadersRead,ct);init.EnsureSuccessStatusCode();
            using var req=new HttpRequestMessage(enabled.HasValue?HttpMethod.Put:HttpMethod.Get,new Uri(Origin,"api/wd/v1/admin/windows-banners"));
            req.Headers.Add("Origin",Origin.GetLeftPart(UriPartial.Authority));req.Headers.CacheControl=new(){NoStore=true};
            if(enabled.HasValue){
                var csrf=jar.GetCookies(Origin)["__Host-wd-rust-form"]?.Value;
                if(csrf==null||!Regex.IsMatch(csrf,@"\A[A-Za-z0-9_-]{43}\z"))throw new UnauthorizedAccessException();
                req.Headers.Add("X-WD-CSRF",csrf);req.Content=JsonContent.Create(new{enabled=enabled.Value});
            }
            using var r=await client.SendAsync(req,ct);r.EnsureSuccessStatusCode();
            var j=await r.Content.ReadFromJsonAsync<JsonElement>(cancellationToken:ct);
            var actual=j.GetProperty("enabled").GetBoolean();if(enabled.HasValue&&actual!=enabled.Value)throw new InvalidOperationException();return actual;
        }finally{serial.Release();}
    }
}
public sealed partial class MainWindow
{
    private bool bannerSync;
    private ToggleSwitch? serviceBanner;
    private FrameworkElement ReceiverControls(){
        var box=new StackPanel{Spacing=8};
        var toggle=new ToggleSwitch{Header="Windows 通知弹窗",OnContent="开启",OffContent="关闭",IsEnabled=false};NativePanelTheme.Attach(toggle);
        serviceBanner=toggle;
        toggle.Loaded+=async(_,_)=>await SyncBanner(null);
        toggle.Toggled+=async(_,_)=>{if(!bannerSync&&toggle.IsEnabled)await SyncBanner(toggle.IsOn);};
        var chat=new Button{Content="打开互通对话",MinHeight=40};NativePanelTheme.Attach(chat);chat.Click+=(s,e)=>ShowHistory(s,e);
        var history=new Button{Content="打开历史通知",MinHeight=40};NativePanelTheme.Attach(history);history.Click+=(s,e)=>ShowNotices(s,e);
        box.Children.Add(toggle);box.Children.Add(chat);box.Children.Add(history);
        return box;
    }
    private async Task SyncBanner(bool? desired){
        if(bannerSync||capture||session.ResourceReader is not BigMessages reader)return;
        bannerSync=true;
        try{
            var enabled=await reader.BannerPreference(desired,CancellationToken.None);
            if(serviceBanner!=null){serviceBanner.IsOn=enabled;serviceBanner.IsEnabled=true;}
            if(ReceivePopups.IsOn!=enabled){ReceivePopups.IsOn=enabled;popupCursor=null;}
        }catch{if(serviceBanner!=null)serviceBanner.IsEnabled=false;}
        finally{bannerSync=false;}
    }
}

