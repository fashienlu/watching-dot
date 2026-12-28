using System.Runtime.InteropServices.WindowsRuntime;
using System.IO;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using System;
using System.Linq;
using System.Text.Json;
using System.Threading.Tasks;

namespace WatchingDot;

public record HistoryRow(long Seq, DateTimeOffset At, string Origin, string Kind, string Flag, string Title, string Body, string? FileId=null, int Bytes=0, string? Digest=null,string? Rgba32=null, bool IsNotice=false, bool IsReceipt=false, bool Outgoing=false, string? NoticeState=null, string? GroupHeading=null,string? AppLabel=null)
{
    public Microsoft.UI.Xaml.Media.Imaging.WriteableBitmap? SourceIcon {
        get {
            if(Rgba32?.Length!=5464) return null;
            var raw=new byte[4096];
            if(!Convert.TryFromBase64String(Rgba32,raw,out int n)||n!=4096)return null;
            for(int i=0;i<n;i+=4){
                int alpha=raw[i+3], red=raw[i];
                raw[i]=(byte)((raw[i+2]*alpha+127)/255);
                raw[i+1]=(byte)((raw[i+1]*alpha+127)/255);
                raw[i+2]=(byte)((red*alpha+127)/255);
            }
            var bitmap=new Microsoft.UI.Xaml.Media.Imaging.WriteableBitmap(32,32);
            using(var pixels=bitmap.PixelBuffer.AsStream())pixels.Write(raw,0,n);
            bitmap.Invalidate();
            return bitmap;
        }
    }
    public Visibility GroupVisibility => string.IsNullOrEmpty(GroupHeading)?Visibility.Collapsed:Visibility.Visible;
    public string DisplayApp=>string.IsNullOrWhiteSpace(AppLabel)?"应用名称未获取":AppLabel;
    public string NoticeMeta=>$"{At:MM/dd HH:mm:ss}  ·  {Kind}  ·  {Flag}";
    public Visibility NoticeVisibility=>IsNotice?Visibility.Visible:Visibility.Collapsed;
    public Visibility ChatVisibility=>IsNotice?Visibility.Collapsed:Visibility.Visible;
    public string Caption => $"{Origin}   ·   {At:MM/dd HH:mm:ss}   ·   {Kind}   ·   {Flag}";
}

public sealed class HistoryBubbleTemplateSelector : DataTemplateSelector
{
    public DataTemplate? IncomingTemplate { get; set; }
    public DataTemplate? OutgoingTemplate { get; set; }
    protected override DataTemplate SelectTemplateCore(object item) =>
        (item is HistoryRow { Outgoing: true } ? OutgoingTemplate : IncomingTemplate)!;
    protected override DataTemplate SelectTemplateCore(object item, DependencyObject container) =>
        SelectTemplateCore(item);
}

public sealed partial class MainWindow
{
    private HistoryRow[] historyRows = Array.Empty<HistoryRow>();
    private long historyCursor, policyRevision = -1;
    private bool hasOlderHistory, loadingOlder;
    private bool loadingHistory;
    private static string Field(JsonElement e, string key) =>
        e.TryGetProperty(key, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";
    private static HistoryRow FromEvent(JsonElement e)
    {
        string? fileId=null, digest=null, rgba=null, appLabel=null;int size=0;
        var sent = Field(e, "source") == "big";
        var origin = sent ? "Big" : "Flip 2";
        var kind = Field(e, "kind");
        var isNotice=kind=="notification";
        var noticeState="";
        var body = Field(e, "body");
        var title = sent ? "Big → Flip 2" : "Flip 2 → Big";
        var state = sent ? "已入库" : "已接收";
        var at = e.GetProperty("at").GetInt64();
        var id = Field(e, "id");
        if (kind == "notification")
        {
            kind = Field(e, "notificationType") is { Length: > 0 } k ? k : "类型未提供";
            var split=kind.IndexOf(" · ",StringComparison.Ordinal);
            if(split>0 && kind[..split] is "实时" or "常驻" or "前台服务"){noticeState=kind[..split];kind=kind[(split+3)..];}
            kind=kind.Split(" / ",StringSplitOptions.None)[0];
            if(e.TryGetProperty("capture",out var cap)&&cap.ValueKind==JsonValueKind.Object){
                state=Field(cap,"state") switch {"posted"=>"发布","updated"=>"更新","removed"=>"移除",_=>"未知"};
                rgba=Field(cap,"rgba32"); appLabel=Field(cap,"appLabel");
            } else state="未知";
            if (Field(e, "app") is { Length: > 0 } app) origin = app; if(string.IsNullOrWhiteSpace(appLabel)||appLabel==origin)appLabel=Field(e,"appLabel"); if(appLabel==origin)appLabel=null;
            title = Field(e, "title") is { Length: > 0 } t ? t : origin;
            if (e.TryGetProperty("publishedAt", out var pub) && pub.ValueKind == JsonValueKind.Number &&
                pub.TryGetInt64(out var original) && original is > 0 and <= 253402300799) at = original;
        }
        else if (kind == "attachment")
        {
            var file = e.GetProperty("attachment");
            body = Field(file, "name"); fileId=Field(file,"file_id");digest=Field(file,"sha256");size=file.GetProperty("size").GetInt32();
            kind = System.IO.Path.GetExtension(body).ToLowerInvariant() is ".jpg" or ".jpeg" or ".png" or ".webp" or ".gif" or ".heic" ? "图片" : "附件";
        }
        else if ((sent && id.StartsWith("wdnotice.") && body.StartsWith("WDN1 ")) ||
                 (!sent && id.StartsWith("wdack.") && body.StartsWith("WDA1 ")))
        {
            kind = sent ? "WD 通知" : "发布回执";
            try
            {
                using var doc = JsonDocument.Parse(body.Substring(5));
                var item = doc.RootElement;
                if (item.ValueKind == JsonValueKind.Object)
                {
                    title = sent ? Field(item,"title") : "Flip 2 · " + Field(item,"op");
                    body = sent ? Field(item,"body") : Field(item,"status");
                }
            }
            catch (JsonException) { kind = "文字"; }
        }
        else kind = "文字";
        return new HistoryRow(e.GetProperty("seq").GetInt64(), DateTimeOffset.FromUnixTimeSeconds(at).ToLocalTime(), origin, kind, state, title, body,fileId,size,digest,rgba,isNotice,!sent&&id.StartsWith("wdack."),sent,noticeState,AppLabel:appLabel);
    }
    private async void ConnectMessages(object sender,RoutedEventArgs args)
    {
        if(capture||loadingHistory||exiting)return;
        loadingHistory=true;
        historyRows=Array.Empty<HistoryRow>();historyCursor=0;policyRevision=-1;hasOlderHistory=false;LoadOlderButton.Visibility=Visibility.Collapsed;LoadOlderButton.IsEnabled=false;SetupHistory();
        HistoryStatus.Text="正在验证 Big 与 Flip 2";
        bannerSync=true;ReceivePopups.IsOn=false;bannerSync=false;popupCursor=null;ChatComposer.Visibility=Visibility.Collapsed;
        try { await session.ConnectMessages(); UpdateMessageMode(); await SyncBanner(null); }
        catch { HistoryStatus.Text="未连接，请检查配对或 HTTPS 登录";return; }
        finally { loadingHistory=false; }
        await RefreshHistoryAsync();
    }
    private bool transferring;
    private async Task Transfer(Func<Task> action){
        if(transferring||!session.Direct||session.MessagePeer==null)return;
        transferring=true;ChatComposer.IsHitTestVisible=false;
        try{await action();await RefreshHistoryAsync();}
        catch{HistoryStatus.Text="未确认完成，请检查连接和历史后再试";}
        finally{transferring=false;ChatComposer.IsHitTestVisible=true;}
    }
    private string? draftText,draftId;
    private async void SendChat(object sender,RoutedEventArgs args){
        var text=ChatInput.Text;if(string.IsNullOrWhiteSpace(text))return;
        if(text!=draftText){draftText=text;draftId=Guid.NewGuid().ToString("N");}
        var id=draftId!;
        await Transfer(async()=>{
            await session.Messages.SendText(text,id,System.Threading.CancellationToken.None);
            if(ChatInput.Text==text)ChatInput.Text="";
            draftText=draftId=null;
        });
    }
    private async void ShareFile(object sender,RoutedEventArgs args){
        using var picker=new System.Windows.Forms.OpenFileDialog{Multiselect=false,CheckFileExists=true};
        if(picker.ShowDialog()!=System.Windows.Forms.DialogResult.OK)return;
        await Transfer(async()=>{
            using var stream=picker.OpenFile();
            if(stream.Length is <1 or >8388608)throw new ArgumentException();
            var data=new byte[checked((int)stream.Length)];
            await stream.ReadExactlyAsync(data);
            await session.Messages.Upload(System.IO.Path.GetFileName(picker.FileName),data,Guid.NewGuid().ToString("N"),System.Threading.CancellationToken.None);
        });
    }
    private async void SaveFile(object sender,RoutedEventArgs args){
        if(Events.SelectedItem is not HistoryRow row||string.IsNullOrWhiteSpace(row.FileId)||row.Digest==null){HistoryStatus.Text="请先选择一条附件";return;}
        using var picker=new System.Windows.Forms.SaveFileDialog{FileName=System.IO.Path.GetFileName(row.Body),OverwritePrompt=true};
        if(picker.ShowDialog()!=System.Windows.Forms.DialogResult.OK)return;
        await Transfer(async()=>{
            var bytes=await session.Messages.Download(row.FileId,row.Bytes,row.Digest,System.Threading.CancellationToken.None);
            await System.IO.File.WriteAllBytesAsync(picker.FileName,bytes);
        });
    }
    private long? popupCursor;
    private async void PopupPreference(object sender,RoutedEventArgs args){
        popupCursor=null;
        if(!bannerSync&&session.Direct)await SyncBanner(ReceivePopups.IsOn);
        if(ReceivePopups.IsOn && session.Direct && !loadingHistory)_=RefreshHistoryAsync();
    }
    private async Task ShowNewNotices(Reply reply){
        if(!session.Direct || !ReceivePopups.IsOn || reply.Events==null)return;
        var since=popupCursor;
        if(!since.HasValue){if(!reply.More)popupCursor=reply.Cursor;return;}
        popupCursor=reply.Cursor;
        var fresh=reply.Events.Where(e=>e.GetProperty("seq").GetInt64()>since.Value &&
            Field(e,"source")==session.MessagePeer && Field(e,"target")=="big" && Field(e,"kind")=="notification" && (!e.TryGetProperty("capture",out var cap)||cap.ValueKind!=JsonValueKind.Object||Field(cap,"state")=="posted")).ToArray();
        if(fresh.Length==0 || !await session.Messages.BannersAllowed() || exiting || !ReceivePopups.IsOn)return;
        var row=FromEvent(fresh[^1]);
        var title=(fresh.Length>1?$"{fresh.Length} 条 · ":"")+row.Origin+" · "+row.Title;
        var text=string.IsNullOrWhiteSpace(row.Body)?"新通知":row.Body;
        // OS controls focus mode and suppression. Requesting a banner does not prove display.
        try{icon.ShowBalloonTip(5000,title[..Math.Min(60,title.Length)],text[..Math.Min(240,text.Length)],System.Windows.Forms.ToolTipIcon.Info);}
        catch{bannerSync=true;ReceivePopups.IsOn=false;bannerSync=false;HistoryStatus.Text="Windows 横幅不可用";}
    }
    private async Task RefreshHistoryAsync()
    {
        if(session.Direct && session.MessagePeer==null)return;
        if (!session.Direct || loadingHistory || capture || exiting || ((History.Visibility != Visibility.Visible || !AppWindow.IsVisible) && !(session.Direct && ReceivePopups.IsOn))) return;
        loadingHistory = true;
        try
        {
            var peer=session.MessagePeer;
            if(string.IsNullOrWhiteSpace(peer))throw new InvalidOperationException();
            var initial=historyCursor==0&&historyRows.Length==0;
            var reply=initial
                ? await session.MessageAsync(new{op="history-page",peer,after=0,before=0},System.Threading.CancellationToken.None)
                : await session.MessageAsync(new{op="history-page",peer,after=historyCursor},System.Threading.CancellationToken.None);
            if(exiting)return;
            if(!reply.Ok||reply.Events==null||reply.Cursor<historyCursor||reply.More&&reply.Cursor==historyCursor)
                throw new InvalidOperationException();
            if(policyRevision!=-1&&policyRevision!=reply.PolicyRev){
                historyRows=Array.Empty<HistoryRow>();historyCursor=0;policyRevision=-1;hasOlderHistory=false;popupCursor=null;SetupHistory();return;
            }
            policyRevision=reply.PolicyRev;
            if(reply.Events.Length>0){
                var incoming=reply.Events.Select(FromEvent).ToArray();
                historyRows=historyRows.Concat(incoming).GroupBy(r=>r.Seq).Select(g=>g.First()).OrderBy(r=>r.Seq).ToArray();
                var filters=new[]{Kind,Origin,Flag};
                var selection=filters.Select(x=>x.SelectedItem as string).ToArray();
                historyReady=false;PopulateFilters();
                for(int i=0;i<filters.Length;i++)filters[i].SelectedIndex=Math.Max(0,Array.IndexOf((string[])filters[i].ItemsSource,selection[i]));
                historyReady=true;FilterHistory(this,EventArgs.Empty);
            }
            historyCursor=Math.Max(historyCursor,reply.Cursor);
            if(initial)hasOlderHistory=reply.HasOlder;
            await ShowNewNotices(reply);
            LoadOlderButton.IsEnabled=hasOlderHistory;
            LoadOlderButton.Visibility=hasOlderHistory?Visibility.Visible:Visibility.Collapsed;
            HistoryStatus.Text=$"Flip 2 · {historyRows.Length} 条"+(hasOlderHistory?" · 可加载更早记录":"");
        }
        catch{
            historyRows=Array.Empty<HistoryRow>();historyCursor=0;policyRevision=-1;hasOlderHistory=false;popupCursor=null;SetupHistory();
            HistoryStatus.Text="未确认配对或历史读取失败";
        }
        finally{loadingHistory=false;}
    }
    private async void LoadOlderHistory(object sender,RoutedEventArgs args)
    {
        if(loadingHistory||loadingOlder||!hasOlderHistory||historyRows.Length==0||!session.Direct||exiting)return;
        loadingOlder=true;LoadOlderButton.IsEnabled=false;
        try{
            var anchor=Events.SelectedItem as HistoryRow ?? historyRows.FirstOrDefault();
            var before=historyRows[0].Seq;
            var reply=await session.MessageAsync(new{op="history-page",peer=session.MessagePeer,after=0,before},System.Threading.CancellationToken.None);
            if(!reply.Ok||reply.Events==null||(reply.Events.Length>0&&reply.Cursor>=before))throw new InvalidOperationException();
            var older=reply.Events.Select(FromEvent).ToArray();
            if(older.Any(r=>r.Seq>=before))throw new InvalidOperationException();
            historyRows=older.Concat(historyRows).GroupBy(r=>r.Seq).Select(g=>g.First()).OrderBy(r=>r.Seq).ToArray();
            hasOlderHistory=reply.HasOlder;
            var filters=new[]{Kind,Origin,Flag};var selection=filters.Select(x=>x.SelectedItem as string).ToArray();
            historyReady=false;PopulateFilters();
            for(int i=0;i<filters.Length;i++)filters[i].SelectedIndex=Math.Max(0,Array.IndexOf((string[])filters[i].ItemsSource,selection[i]));
            historyReady=true;FilterHistory(this,EventArgs.Empty);
            if(anchor!=null)Events.ScrollIntoView(historyRows.FirstOrDefault(r=>r.Seq==anchor.Seq));
            LoadOlderButton.Visibility=hasOlderHistory?Visibility.Visible:Visibility.Collapsed;
            HistoryStatus.Text=$"Flip 2 · {historyRows.Length} 条"+(hasOlderHistory?" · 可加载更早记录":" · 已到最早");
        }catch{HistoryStatus.Text="更早记录加载失败，请重试";LoadOlderButton.IsEnabled=true;}
        finally{loadingOlder=false;}
    }    private bool historyReady,notificationsOnly;
    private void PopulateFilters()
    {
        Kind.ItemsSource = historyRows.Where(r=>r.IsNotice&&!r.Outgoing).Select(r => r.Kind).Distinct().Prepend("全部类型").ToArray();
        Origin.ItemsSource = historyRows.Where(r=>r.IsNotice&&!r.Outgoing).Select(r => r.Origin).Distinct().Prepend("全部来源").ToArray();
        Flag.ItemsSource = new[]{"全部状态","发布","更新","移除","实时","常驻","前台服务"};
    }
    private void SetupHistory()
    {
        hasOlderHistory=false;LoadOlderButton.Visibility=Visibility.Collapsed;LoadOlderButton.IsEnabled=false;
        HistoryStatus.Text = "请先连接 Big";
        historyReady = false;
        PopulateFilters();
        ResetHistory(this, new RoutedEventArgs());
    }
    private void ShowHistory(object sender, RoutedEventArgs args)=>ShowMessageMode(false);
    private void ShowNotices(object sender, RoutedEventArgs args)=>ShowMessageMode(true);
    private void ShowMessageMode(bool notices)
    {
        Navigate(false);
        servicePage="receiver";
        StopMedia();Body.Visibility = Visibility.Collapsed;
        History.Visibility = Visibility.Visible;SyncDetailChrome();
        Refresh.Visibility = Visibility.Collapsed;
        notificationsOnly=notices;
        UpdateMessageMode();
        ResetHistory(this,new RoutedEventArgs());
        if(!session.Direct&&!capture)ConnectMessages(this,new RoutedEventArgs());else _ = RefreshHistoryAsync();
        SelectNav(ServicesNav);
    }
    private void UpdateMessageMode()
    {
        if(History.Visibility==Visibility.Visible)PageTitle.Text=notificationsOnly?"历史通知":"Flip 2 消息";
        foreach(var button in new[]{ChatMode,NoticeMode}){
            bool selected=(button==NoticeMode)==notificationsOnly;
            button.Background=selected ? NavPill.Background : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            if(selected)button.Foreground=new SolidColorBrush(Microsoft.UI.Colors.White);
            else button.ClearValue(Control.ForegroundProperty);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetItemStatus(button,selected?"已选中":"");
        }
        ChatMode.FontWeight=notificationsOnly?Microsoft.UI.Text.FontWeights.Normal:Microsoft.UI.Text.FontWeights.SemiBold;
        NoticeMode.FontWeight=notificationsOnly?Microsoft.UI.Text.FontWeights.SemiBold:Microsoft.UI.Text.FontWeights.Normal;
        NoticeFilters.Visibility=notificationsOnly?Visibility.Visible:Visibility.Collapsed;
        ChatComposer.Visibility=!notificationsOnly&&session.Direct?Visibility.Visible:Visibility.Collapsed;
        SendNoticeButton.Visibility=notificationsOnly?Visibility.Collapsed:Visibility.Visible;
        LatestButton.Visibility=notificationsOnly?Visibility.Collapsed:Visibility.Visible;
        ChatFilters.Visibility=notificationsOnly?Visibility.Collapsed:Visibility.Visible;
    }
    private void FilterHistory(object sender, object args)
    {
        if (!historyReady) return;
        var text=Query.Text.Trim();
        var rows=historyRows.Where(r=>notificationsOnly?r.IsNotice&&!r.Outgoing:!r.IsNotice&&!r.IsReceipt);
        if(notificationsOnly){
            var from=Day.Date?.Date;var to=EndDay.Date?.Date;
            rows=rows.Where(r=>(Kind.SelectedIndex<=0||r.Kind==Kind.SelectedItem as string)&&
              (Flag.SelectedIndex<=0||r.Flag==Flag.SelectedItem as string||r.NoticeState==Flag.SelectedItem as string)&&
              (Origin.SelectedIndex<=0||r.Origin==Origin.SelectedItem as string)&&
              (!from.HasValue||r.At.LocalDateTime.Date>=from.Value)&&(!to.HasValue||r.At.LocalDateTime.Date<=to.Value)&&
              (!from.HasValue||!to.HasValue||from.Value<=to.Value));
        }
        if(!notificationsOnly){
            var from=ChatFrom.Date?.Date;var to=ChatTo.Date?.Date;
            var ext=ChatExtension.Text.Trim().TrimStart('.');
            rows=rows.Where(r=>(ChatDirection.SelectedIndex<=0||(ChatDirection.SelectedIndex==1)==r.Outgoing)&&
                (ChatKind.SelectedIndex<=0||ChatKind.SelectedIndex==1&&r.Kind=="文字"||ChatKind.SelectedIndex==2&&r.Kind=="图片"||ChatKind.SelectedIndex==3&&r.FileId!=null)&&
                (ext.Length==0||r.FileId!=null&&r.Body.EndsWith("."+ext,StringComparison.OrdinalIgnoreCase))&&
                (!from.HasValue||r.At.LocalDateTime.Date>=from.Value)&&(!to.HasValue||r.At.LocalDateTime.Date<=to.Value));
        }
        rows=rows.Where(r=>new[]{r.Title,r.Body,r.Origin,r.DisplayApp,r.Kind,r.Flag,r.NoticeState??""}.Any(v=>v.Contains(text,StringComparison.OrdinalIgnoreCase)));
        if(notificationsOnly){
            rows=NoticeOrder.SelectedIndex==1?rows.OrderBy(r=>r.At).ThenBy(r=>r.Seq):rows.OrderByDescending(r=>r.At).ThenByDescending(r=>r.Seq);
            if(NoticeGroup.SelectedIndex!=3){
                rows=rows.GroupBy(r=>NoticeGroup.SelectedIndex switch{1=>r.Origin,2=>r.Kind,_=>r.At.ToString("yyyy/MM/dd")})
                 .SelectMany(g=>g.Select((r,i)=>i==0?r with{GroupHeading=g.Key}:r));
            }
        } else rows=rows.OrderBy(r=>r.Seq);
        Events.ItemsSource=rows.ToArray();
    }
    private void ResetHistory(object sender, RoutedEventArgs args)
    {
        historyReady = false;
        Kind.SelectedIndex = Origin.SelectedIndex = Flag.SelectedIndex = 0;
        Day.Date = null;EndDay.Date=null;NoticeOrder.SelectedIndex=0;NoticeGroup.SelectedIndex=0;
        Query.Text = ""; ChatFrom.Date=null;ChatTo.Date=null;ChatExtension.Text="";ChatKind.SelectedIndex=0;ChatDirection.SelectedIndex=0;
        historyReady = true;
        FilterHistory(sender, args);
    }
    private void FocusRow(object item)
    {
        Events.SelectedItem = item;
        Events.ScrollIntoView(item);
    }
    private void LocateEvent(object sender, ItemClickEventArgs args) => DispatcherQueue.TryEnqueue(() => FocusRow(args.ClickedItem));
    private void GoOldest(object sender, Microsoft.UI.Xaml.Input.DoubleTappedRoutedEventArgs args){if(Events.ItemsSource is HistoryRow[] rows&&rows.Length>0)FocusRow(rows[0]);}
    private void GoLatest(object sender, RoutedEventArgs args) { if(Events.ItemsSource is HistoryRow[] rows&&rows.Length>0)FocusRow(rows.OrderBy(r=>r.At).ThenBy(r=>r.Seq).Last()); }
}
