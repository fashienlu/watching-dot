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
        Stop();entries.Children.Clear();status.Text="正在读取录像目录…";
        using var timeout=CancellationTokenSource.CreateLinkedTokenSource(DialogToken());timeout.CancelAfter(TimeSpan.FromSeconds(12));
        var clips=await Reader().ReadNativeClips(timeout.Token);timeout.Token.ThrowIfCancellationRequested();
        status.Text=$"手机共 {clips.Count} 段录像；本次显示 {clips.Entries.Length} 段。";
        // Limit realized controls; the scroll content is small and remains responsive.
        var page=new ListView{SelectionMode=ListViewSelectionMode.Single,IsItemClickEnabled=true,MaxHeight=240,ItemsSource=Array.ConvertAll(clips.Entries,x=>new ClipRow(x))};
        page.ItemClick+=async(_,e)=>{if(e.ClickedItem is ClipRow item&&item.Clip.PlaybackId!=null)await Run(()=>PlayClip(item.Clip));};
        entries.Children.Add(page);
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

