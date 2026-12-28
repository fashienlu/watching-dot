using System.Linq;
using System;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Media.Core;
using Windows.Media.Playback;
using Windows.Storage.Streams;

namespace WatchingDot;
// The modal outlives service-card refreshes. Polling never tears down an active player
// or suppresses service-state updates. Only explicit close/hide/navigation cancels it.
internal sealed class NativeMediaPanel {
    private readonly Func<BigMessages?> reader;
    private readonly bool camera;
    private readonly Func<CancellationToken,Task<NativeMediaState>>? fixtureState;
    private readonly Func<NativeClip,CancellationToken,Task<NativeArchiveStream>>? fixtureClip;
    private readonly StackPanel root=new(){Spacing=8};
    private readonly TextBlock status=new(){TextWrapping=TextWrapping.Wrap};
    private readonly TextBlock summary=new(){TextWrapping=TextWrapping.Wrap};
    private readonly Button refresh=new(){Content="刷新状态"};
    private readonly Button list=new(){Content="录像目录"};
    private readonly Button live=new(){Content="观看直播"};
    private readonly Button control=new(){Content="直播设置"};
    private readonly Button stop=new(){Content="停止观看"};
    private readonly StackPanel entries=new(){Spacing=5};
    private readonly MediaPlayerElement view=new(){AreTransportControlsEnabled=true,Height=220,Visibility=Visibility.Collapsed};
    private readonly ScrollViewer scroll=new(){VerticalScrollBarVisibility=ScrollBarVisibility.Auto,MaxHeight=520};
    private CancellationTokenSource? lifetime,dialogLifetime;
    private IRandomAccessStream? archive;
    private MediaPlayer? player;
    private MediaSource? source;
    private IDisposable? transport;
    private ContentDialog? dialog;
    private NativeMediaState? current;
    private bool busy,confirm;
    internal NativeMediaPanel(Func<BigMessages?> reader,bool camera,Func<CancellationToken,Task<NativeMediaState>>? fixtureState=null,Func<NativeClip,CancellationToken,Task<NativeArchiveStream>>? fixtureClip=null) {
        this.reader=reader;this.camera=camera;this.fixtureState=fixtureState;this.fixtureClip=fixtureClip;
        root.Children.Add(summary);root.Children.Add(refresh);root.Children.Add(live);if(camera)root.Children.Add(list);else root.Children.Add(control);
        root.Children.Add(status);root.Children.Add(stop);root.Children.Add(view);root.Children.Add(entries);scroll.Content=root;
        live.IsEnabled=false;control.IsEnabled=false;stop.IsEnabled=false;status.Text="按需观看，不自动加载画面。";
        refresh.Click+=async(_,_)=>await Run(LoadStatus);
        live.Click+=async(_,_)=>await Run(PlayLive);list.Click+=async(_,_)=>await Run(Load);
        control.Click+=async(_,_)=>{if(current is null)return;if(!confirm){confirm=true;control.Content=current.Enabled?"确认关闭直播":"确认开启直播";return;}await Run(ChangeLive);};
        stop.Click+=(_,_)=>{Stop();status.Text="已停止观看。";};
    }
    internal Button LaunchButton(Func<XamlRoot?> getRoot) {
        var b=new Button{Content=camera?"监控与录像":"录屏直播",MinHeight=40,HorizontalAlignment=HorizontalAlignment.Stretch};
        b.Click+=async(_,_)=>{var xr=getRoot();if(xr!=null)await Open(xr);};return b;
    }
    private BigMessages Reader()=>reader()??throw new InvalidOperationException();
    private CancellationToken DialogToken()=>dialogLifetime?.Token??throw new OperationCanceledException();
    private async Task Open(XamlRoot xr) {
        if(dialog!=null||busy)return;
        current=null;confirm=false;entries.Children.Clear();summary.Text="正在读取状态…";
        var lifetime=new CancellationTokenSource();dialogLifetime=lifetime;
        var d=new ContentDialog{XamlRoot=xr,Title=camera?"监控与手机录像":"桌面录屏直播",CloseButtonText="关闭",Content=scroll};
        dialog=d;d.Opened+=async(_,_)=>await Run(LoadStatus);
        d.Closing+=(_,_)=>{lifetime.Cancel();Stop();};
        try{await d.ShowAsync();}finally{lifetime.Cancel();Stop();d.Content=null;dialog=null;dialogLifetime=null;lifetime.Dispose();entries.Children.Clear();}
    }
    internal async Task AssertFixture(XamlRoot root,NativeClip clip,Action refresh){
        if(fixtureState==null||fixtureClip==null)throw new InvalidOperationException();
        var modal=Open(root);
        try{for(int i=0;i<80&&current==null;i++)await Task.Delay(100);if(current?.Active!=true||dialog==null||player!=null)throw new InvalidOperationException("Media modal initial state");
            await Run(()=>PlayClip(clip));
            for(int i=0;i<100&&(player==null||player.PlaybackSession.Position.TotalMilliseconds<180);i++)await Task.Delay(100);
            var running=player;if(running==null||running.PlaybackSession.Position.TotalMilliseconds<180)throw new InvalidOperationException("Modal playback failed");
            refresh();await Task.Delay(250);if(player!=running||dialog==null||!stop.IsEnabled)throw new InvalidOperationException("Card refresh disturbed media");
        }finally{Close();await modal.WaitAsync(TimeSpan.FromSeconds(5));}
        if(dialog!=null||player!=null||lifetime!=null)throw new InvalidOperationException("Modal resources retained");
    }
    internal void Close(){dialogLifetime?.Cancel();Stop();dialog?.Hide();}
    private void Controls() {
        refresh.IsEnabled=!busy;list.IsEnabled=!busy;live.IsEnabled=!busy&&current?.Active==true;
        control.IsEnabled=!busy&&current!=null; if(!confirm)control.Content=current?.Enabled==true?"关闭直播":"开启直播";
    }
    private async Task Run(Func<Task> op){
        if(busy||dialogLifetime is null||dialogLifetime.IsCancellationRequested)return;
        busy=true;Controls();
        try{await op();}
        catch(OperationCanceledException){if(dialogLifetime?.IsCancellationRequested==false)status.Text="已停止或读取超时。";}
        catch(Exception){Stop();current=null;summary.Text="状态暂不可用，请刷新核对。";status.Text="当前操作未确认，不自动重试。";}
        finally{busy=false;Controls();}
    }
    private async Task LoadStatus(){
        current=null;confirm=false;Controls();
        using var timeout=CancellationTokenSource.CreateLinkedTokenSource(DialogToken());timeout.CancelAfter(TimeSpan.FromSeconds(12));
        current=fixtureState is null?await Reader().ReadNativeMediaState(camera,timeout.Token):await fixtureState(timeout.Token);
        timeout.Token.ThrowIfCancellationRequested();
        summary.Text=(current.Active?"直播可用":current.Enabled?"尚无活跃直播":"直播已关闭")+(current.ArchiveText==null?"":"\n录像："+current.ArchiveText);
        Controls();
    }
    private async Task ChangeLive(){
        if(camera||current==null)return;bool enabled=!current.Enabled;confirm=false;Stop();
        using var timeout=CancellationTokenSource.CreateLinkedTokenSource(DialogToken());timeout.CancelAfter(TimeSpan.FromSeconds(12));
        await Reader().ChangeDesktopLive(enabled,timeout.Token);await LoadStatus();status.Text="后端已接受操作，以上为最新状态。";
    }
    private async Task Load(){
        Stop();entries.Children.Clear();status.Text="正在读取录像目录。";
        using var timeout=CancellationTokenSource.CreateLinkedTokenSource(DialogToken());timeout.CancelAfter(TimeSpan.FromSeconds(12));
        var clips=await Reader().ReadNativeClips(timeout.Token);timeout.Token.ThrowIfCancellationRequested();
        status.Text=$"手机上 {clips.Count} 段录像；本次显示 {clips.Entries.Length} 段。";
        if(clips.Count>clips.Entries.Length)status.Text+=" 目录只返回最新片段，未知时段不代表无录像。";
        var days=ArchiveTimeline.Dates(clips.Entries);
        if(days.Length==0){status.Text+=clips.Count==0?" 暂无已封存录像。":" 无法确认录像时间。";return;}
        var chosen=days[0];
        var date=new TextBox{Header="录像日期",Text=chosen.ToString("yyyy-MM-dd",System.Globalization.CultureInfo.InvariantCulture),Width=140};
        var recent=new ComboBox{Header="已列日期",ItemsSource=days.Select(d=>d.ToString("yyyy-MM-dd",System.Globalization.CultureInfo.InvariantCulture)).ToArray(),SelectedIndex=0};
        var apply=new Button{Content="应用日期",VerticalAlignment=VerticalAlignment.Bottom};
        var today=new Button{Content="全天",VerticalAlignment=VerticalAlignment.Bottom};
        var start=new ComboBox{Header="开始",ItemsSource=Enumerable.Range(0,48).Select(ArchiveTimeline.Label).ToArray(),SelectedIndex=0};
        var end=new ComboBox{Header="结束",ItemsSource=Enumerable.Range(1,48).Select(ArchiveTimeline.Label).ToArray(),SelectedIndex=47};
        var dateBar=new StackPanel{Orientation=Orientation.Horizontal,Spacing=6};
        dateBar.Children.Add(date);dateBar.Children.Add(apply);dateBar.Children.Add(recent);dateBar.Children.Add(today);
        var rangeBar=new StackPanel{Orientation=Orientation.Horizontal,Spacing=6};
        rangeBar.Children.Add(start);rangeBar.Children.Add(end);
        var hint=new TextBlock{TextWrapping=TextWrapping.Wrap};
        var legend=new TextBlock{Text="蓝色＝当前时段，有数字＝已列录像，未知＝目录未覆盖",TextWrapping=TextWrapping.Wrap,FontSize=11};
        var grid=new Grid{ColumnSpacing=4,RowSpacing=4};
        const int cols=6;
        for(int i=0;i<cols;i++)grid.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
        for(int i=0;i<48/cols;i++)grid.RowDefinitions.Add(new RowDefinition{Height=GridLength.Auto});
        var page=new ListView{SelectionMode=ListViewSelectionMode.Single,IsItemClickEnabled=true,MaxHeight=240};
        var back=new Button{Content="返回时间网格",HorizontalAlignment=HorizontalAlignment.Right};
        back.Click+=(_,_)=>grid.StartBringIntoView();
        page.ItemClick+=async(_,e)=>{if(e.ClickedItem is ClipRow item&&item.Clip.PlaybackId!=null){await Run(()=>PlayClip(item.Clip));if(view.Visibility==Visibility.Visible)view.StartBringIntoView();}};
        var day=ArchiveTimeline.Day(clips.Count,clips.Entries,chosen);
        var buttons=new Button[48];
        bool updating=false;
        void SetRange(int first,int until){
            updating=true;start.SelectedIndex=first;end.SelectedIndex=until-1;updating=false;Filter();
        }
        void Filter(){
            if(updating)return;
            int first=start.SelectedIndex,until=end.SelectedIndex+1;
            if(first<0||until<=first)return;
            var rows=ArchiveTimeline.Range(day,first,until);
            page.ItemsSource=rows.Select(x=>new ClipRow(x)).ToArray();
            hint.Text=$"{chosen:yyyy-MM-dd} · {ArchiveTimeline.Label(first)}–{ArchiveTimeline.Label(until)} · {rows.Length} 段"+(day.Slots.Skip(first).Take(until-first).Any(x=>x.Unknown)?" · 含未知时段":"");
            for(int i=0;i<48;i++){
                var slot=day.Slots[i];var b=buttons[i];if(b==null)continue;
                bool selected=i>=first&&i<until&&slot.Entries.Length>0;
                b.ClearValue(Control.BackgroundProperty);b.ClearValue(Control.ForegroundProperty);
                if(selected){b.Background=new Microsoft.UI.Xaml.Media.SolidColorBrush(Windows.UI.Color.FromArgb(255,0,120,212));b.Foreground=new Microsoft.UI.Xaml.Media.SolidColorBrush(Windows.UI.Color.FromArgb(255,255,255,255));}
            }
        }
        for(int i=0;i<48;i++){
            int slotIndex=i;
            var b=new Button{HorizontalAlignment=HorizontalAlignment.Stretch,MinHeight=44,Padding=new Thickness(1,3,1,3)};
            buttons[i]=b;Grid.SetColumn(b,i%cols);Grid.SetRow(b,i/cols);grid.Children.Add(b);
            b.Click+=async(_,_)=>{
                var slot=day.Slots[slotIndex];SetRange(slotIndex,slotIndex+1);
                if(slot.Entries.Length==1&&slot.Entries[0].PlaybackId!=null){await Run(()=>PlayClip(slot.Entries[0]));if(view.Visibility==Visibility.Visible)view.StartBringIntoView();}
                else page.StartBringIntoView();
            };
        }
        void ChangeDay(DateTime value){
            chosen=value.Date;date.Text=chosen.ToString("yyyy-MM-dd",System.Globalization.CultureInfo.InvariantCulture);day=ArchiveTimeline.Day(clips.Count,clips.Entries,chosen);
            foreach(var slot in day.Slots){
                var b=buttons[slot.Index];var label=ArchiveTimeline.Label(slot.Index);
                string counts=slot.Entries.Length>0?$"{slot.Entries.Length} 段":slot.Unknown?"未知":"—";
                var content=new StackPanel{Spacing=1,HorizontalAlignment=HorizontalAlignment.Center};
                content.Children.Add(new TextBlock{Text=label,FontSize=11,HorizontalAlignment=HorizontalAlignment.Center});
                content.Children.Add(new TextBlock{Text=counts,FontSize=10,HorizontalAlignment=HorizontalAlignment.Center});
                b.Content=content;b.IsEnabled=slot.Entries.Length>0;
                ToolTipService.SetToolTip(b,$"{label}–{ArchiveTimeline.Label(slot.Index+1)} · {counts}"+(slot.Entries.Length>0?$"，{slot.Playable} 段可播放":""));
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b,$"{label} {counts}");
            }
            SetRange(0,48);
        }
        apply.Click+=(_,_)=>{
            if(!ArchiveTimeline.TryDate(date.Text,out var value)||value<days[^1]||value>days[0]){hint.Text=$"日期需介于 {days[^1]:yyyy-MM-dd} 与 {days[0]:yyyy-MM-dd}。";return;}
            ChangeDay(value);
        };
        recent.SelectionChanged+=(_,_)=>{if(recent.SelectedIndex>=0)ChangeDay(days[recent.SelectedIndex]);};
        today.Click+=(_,_)=>SetRange(0,48);
        start.SelectionChanged+=(_,_)=>{if(!updating&&start.SelectedIndex>=0){if(end.SelectedIndex<start.SelectedIndex)SetRange(start.SelectedIndex,start.SelectedIndex+1);else Filter();}};
        end.SelectionChanged+=(_,_)=>{if(!updating&&end.SelectedIndex>=0){if(start.SelectedIndex>end.SelectedIndex)SetRange(end.SelectedIndex,end.SelectedIndex+1);else Filter();}};
        ChangeDay(chosen);
        entries.Children.Add(dateBar);entries.Children.Add(rangeBar);entries.Children.Add(hint);entries.Children.Add(legend);entries.Children.Add(grid);entries.Children.Add(page);entries.Children.Add(back);
    }
    private sealed record ClipRow(NativeClip Clip){public override string ToString()=>$"{Clip.Start} · {Clip.Bytes/1000000.0:F1} MB"+(Clip.PlaybackId==null?" · 不可播放":"");}
    private CancellationToken Begin(){
        Stop();var c=CancellationTokenSource.CreateLinkedTokenSource(DialogToken());lifetime=c;stop.IsEnabled=true;status.Text="正在连接原生播放器…";return c.Token;
    }
    private async Task PlayClip(NativeClip clip){
        var ct=Begin();var stream=fixtureClip is null?await Reader().OpenNativeClip(clip,ct):await fixtureClip(clip,ct);
        if(ct.IsCancellationRequested){stream.Dispose();return;}
        archive=stream.AsRandomAccessStream();source=MediaSource.CreateFromStream(archive,"video/mp4");Attach(source,ct);
    }
    private async Task PlayLive(){
        if(current?.Active!=true)return;
        var ct=Begin();var opened=await NativeHlsPlayer.Open(Reader(),camera,ct);
        if(ct.IsCancellationRequested){opened.Dispose();return;}
        transport=opened;source=opened.Source;Attach(source,ct);
    }
    private void Attach(MediaSource media,CancellationToken ct){
        player=new MediaPlayer{AutoPlay=false,Source=media,IsMuted=true};
        player.MediaOpened+=(p,_)=>view.DispatcherQueue.TryEnqueue(()=>{if(!ct.IsCancellationRequested&&player==p)status.Text="播放已连接。";});
        player.MediaFailed+=(p,_)=>view.DispatcherQueue.TryEnqueue(()=>{if(!ct.IsCancellationRequested&&player==p){Stop();status.Text="媒体暂时无法播放。";}});
        view.SetMediaPlayer(player);view.Visibility=Visibility.Visible;player.Play();stop.IsEnabled=true;
    }
    internal void Stop(){
        var c=lifetime;lifetime=null;c?.Cancel();
        if(player!=null){player.Pause();view.SetMediaPlayer(null);player.Source=null;player.Dispose();player=null;}
        if(transport!=null){transport.Dispose();transport=null;}else source?.Dispose();source=null;
        archive?.Dispose();archive=null;c?.Dispose();view.Visibility=Visibility.Collapsed;stop.IsEnabled=false;
    }
}


