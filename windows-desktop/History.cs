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

public record HistoryRow(long Seq, DateTimeOffset At, string Origin, string Kind, string Flag, string Title, string Body, string? FileId=null, int Bytes=0, string? Digest=null,string? Rgba32=null)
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
    public string Caption => $"{Origin}   ·   {At:MM/dd HH:mm:ss}   ·   {Kind}   ·   {Flag}";
}

public sealed partial class MainWindow
{
    private HistoryRow[] historyRows = Array.Empty<HistoryRow>();
    private static HistoryRow[] SampleRows() => new HistoryRow[] {
        new(1, DateTimeOffset.Now.AddMinutes(-26), "Flip 2", "文字", "已接收", "Flip 2 → Big", "周六上午从博物馆出发。"),
        new(2, DateTimeOffset.Now.AddMinutes(-20), "Big", "图片", "已排队", "Big → Flip 2", "路线.png"),
        new(3, DateTimeOffset.Now.AddMinutes(-12), "日历", "提醒", "实时", "行程提醒", "周六 09:00 · 南门集合"),
        new(4, DateTimeOffset.Now.AddMinutes(-8), "下载管理", "任务进度", "前台服务", "离线地图", "已下载 75%"),
        new(5, DateTimeOffset.Now.AddMinutes(-3), "Flip 2", "附件", "已接收", "Flip 2 → Big", "周末行程.txt")
    };
    private long historyCursor, policyRevision = -1;
    private bool loadingHistory;
    private static string Field(JsonElement e, string key) =>
        e.TryGetProperty(key, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";
    private static HistoryRow FromEvent(JsonElement e)
    {
        string? fileId=null, digest=null, rgba=null;int size=0;
        var sent = Field(e, "source") == "big";
        var origin = sent ? "Big" : "Flip 2";
        var kind = Field(e, "kind");
        var body = Field(e, "body");
        var title = sent ? "Big → Flip 2" : "Flip 2 → Big";
        var state = sent ? "已入库" : "已接收";
        var at = e.GetProperty("at").GetInt64();
        var id = Field(e, "id");
        if (kind == "notification")
        {
            kind = Field(e, "notificationType") is { Length: > 0 } k ? k : "未知";
            if(e.TryGetProperty("capture",out var cap)&&cap.ValueKind==JsonValueKind.Object){
                state=Field(cap,"state") switch {"posted"=>"发布","updated"=>"更新","removed"=>"移除",_=>"未知"};
                rgba=Field(cap,"rgba32");
            } else state="未知";
            if (Field(e, "app") is { Length: > 0 } app) origin = app;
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
        return new HistoryRow(e.GetProperty("seq").GetInt64(), DateTimeOffset.FromUnixTimeSeconds(at).ToLocalTime(), origin, kind, state, title, body,fileId,size,digest,rgba);
    }
    private async void ConnectMessages(object sender,RoutedEventArgs args)
    {
        if(capture||loadingHistory||exiting)return;
        loadingHistory=true;
        historyRows=Array.Empty<HistoryRow>();historyCursor=0;policyRevision=-1;SetupHistory();
        HistoryStatus.Text="正在验证 Big 与 Flip 2";
        ReceivePopups.IsOn=false;popupCursor=null;ChatComposer.Visibility=Visibility.Collapsed;
        try { await session.ConnectMessages(); ChatComposer.Visibility=Visibility.Visible; }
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
    private void PopupPreference(object sender,RoutedEventArgs args){
        popupCursor=null;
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
        catch{ReceivePopups.IsOn=false;HistoryStatus.Text="Windows 横幅不可用";}
    }
    private async Task RefreshHistoryAsync()
    {
        if(session.Direct && session.MessagePeer==null)return;
        if (loadingHistory || capture || exiting || ((History.Visibility != Visibility.Visible || !AppWindow.IsVisible) && !(session.Direct && ReceivePopups.IsOn))) return;
        loadingHistory = true;
        try
        {
            var peer = session.MessagePeer;
            if (string.IsNullOrWhiteSpace(peer)) throw new InvalidOperationException();
            for (var page = 0; page < 12; page++)
            {
                var reply = await session.MessageAsync(new { op="history-page", peer, after=historyCursor },System.Threading.CancellationToken.None);
                if (exiting) return;
                if (!reply.Ok || reply.Events == null || reply.Cursor < historyCursor ||
                    reply.More && reply.Cursor == historyCursor) throw new InvalidOperationException();
                if (policyRevision != -1 && policyRevision != reply.PolicyRev)
                {
                    historyRows = Array.Empty<HistoryRow>(); historyCursor = 0; policyRevision = -1;
                    popupCursor=null;SetupHistory(); continue;
                }
                policyRevision = reply.PolicyRev;
                if (reply.Events.Length > 0)
                {
                    var rows = reply.Events.Select(FromEvent).ToArray();
                    historyRows = historyRows.Concat(rows).ToArray();
                    var filters = new[] { Kind, Origin, Flag };
                    var selection = filters.Select(x=>x.SelectedItem as string).ToArray();
                    historyReady = false;
                    PopulateFilters();
                    for (int i=0; i<filters.Length; i++)
                        filters[i].SelectedIndex = Math.Max(0, Array.IndexOf((string[])filters[i].ItemsSource, selection[i]));
                    historyReady = true;
                    FilterHistory(this, EventArgs.Empty);
                }
                historyCursor = reply.Cursor;
                await ShowNewNotices(reply);
                HistoryStatus.Text = $"Flip 2 · {historyRows.Length} 条" + (reply.More ? " · 正在加载" : "");
                if (!reply.More) break;
            }
        }
        catch
        {
            historyRows = Array.Empty<HistoryRow>(); historyCursor = 0; policyRevision = -1;
            popupCursor=null;SetupHistory();
            HistoryStatus.Text = "未确认配对或历史读取失败";
        }
        finally { loadingHistory = false; }
    }
    private bool historyReady;
    private void PopulateFilters()
    {
        Kind.ItemsSource = historyRows.Select(r => r.Kind).Distinct().Prepend("全部类型").ToArray();
        Origin.ItemsSource = historyRows.Select(r => r.Origin).Distinct().Prepend("全部来源").ToArray();
        Flag.ItemsSource = historyRows.Select(r => r.Flag).Distinct().Prepend("全部状态").ToArray();
    }
    private void SetupHistory()
    {
        if (capture) { historyRows = SampleRows(); HistoryStatus.Text = "Flip 2 · 示例记录"; }
        historyReady = false;
        PopulateFilters();
        ResetHistory(this, new RoutedEventArgs());
    }
    private void ShowHistory(object sender, RoutedEventArgs args)
    {
        Navigate(false);
        Body.Visibility = Visibility.Collapsed;
        History.Visibility = Visibility.Visible;
        _ = RefreshHistoryAsync();
        PageTitle.Text = "消息中心";
        ServicesNav.Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        ServicesNav.ClearValue(Control.ForegroundProperty);
        HistoryNav.Background = new SolidColorBrush(Windows.UI.Color.FromArgb(255, 23, 105, 220));
        HistoryNav.Foreground = new SolidColorBrush(Microsoft.UI.Colors.White);
    }
    private void FilterHistory(object sender, object args)
    {
        if (!historyReady) return;
        var text = Query.Text.Trim();
        Events.ItemsSource = historyRows.Where(r =>
            (Kind.SelectedIndex <= 0 || r.Kind == Kind.SelectedItem as string) &&
            (Flag.SelectedIndex <= 0 || r.Flag == Flag.SelectedItem as string) &&
            (Origin.SelectedIndex <= 0 || r.Origin == Origin.SelectedItem as string) &&
            (Day.Date == null || r.At.LocalDateTime.Date == Day.Date.Value.Date) &&
            new[]{r.Title,r.Body,r.Origin,r.Kind,r.Flag}.Any(v => v.Contains(text, StringComparison.OrdinalIgnoreCase))).ToArray();
    }
    private void ResetHistory(object sender, RoutedEventArgs args)
    {
        historyReady = false;
        Kind.SelectedIndex = Origin.SelectedIndex = Flag.SelectedIndex = 0;
        Day.Date = null;
        Query.Text = "";
        historyReady = true;
        FilterHistory(sender, args);
    }
    private void FocusRow(object item)
    {
        ResetHistory(this, new RoutedEventArgs());
        Events.SelectedItem = item;
        Events.ScrollIntoView(item);
    }
    private void LocateEvent(object sender, ItemClickEventArgs args) => DispatcherQueue.TryEnqueue(() => FocusRow(args.ClickedItem));
    private void GoLatest(object sender, RoutedEventArgs args) { if (historyRows.Length > 0) FocusRow(historyRows[^1]); }
}
