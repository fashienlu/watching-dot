using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Storage.Pickers;

namespace WatchingDot;

internal sealed class NativeDavPanel {
    private readonly Func<BigMessages?> reader;
    private readonly Func<nint> hwnd;
    private readonly StackPanel root=new(){Spacing=8};
    private readonly StackPanel work=new(){Spacing=6};
    private readonly StackPanel browser=new(){Spacing=5};
    private readonly TextBlock status=new(){TextWrapping=TextWrapping.Wrap};
    private readonly TextBox path=new(){PlaceholderText="Big 上经批准的目录绝对路径"};
    private readonly Button refresh=new(){Content="刷新目录"};
    private readonly Button register=new(){Content="登记"};
    private readonly Expander expander=new(){Header="WebDAV 目录管理"};
    private DavSnapshot? latest;
    private bool busy, loaded;
    internal FrameworkElement View=>expander; internal bool IsBusy=>busy;
    internal NativeDavPanel(Func<BigMessages?> reader,Func<nint> hwnd) {
        this.reader=reader;this.hwnd=hwnd;
        var edit=new StackPanel(){Spacing=6};edit.Children.Add(path);edit.Children.Add(register);
        var buttons=new StackPanel(){Orientation=Orientation.Horizontal,Spacing=8};buttons.Children.Add(refresh);
        root.Children.Add(buttons);root.Children.Add(status);work.Children.Add(edit);
        root.Children.Add(work);root.Children.Add(browser);expander.Content=root;
        register.IsEnabled=false;status.Text="展开后读取。";
        expander.Expanding+=async (_,_)=>{if(!loaded)await Run(Load);};
        refresh.Click+=async (_,_)=>await Run(Load);
        register.Click+=async (_,_)=>await Run(async()=>{var v=DavContract.ValidateInput(DavOp.Register,path.Text);await Change(DavOp.Register,v);path.Text="";});
    }
    private BigMessages Reader()=>reader()??throw new InvalidOperationException("管理连接未建立。");
    private static TextBlock Text(string text)=>new(){Text=text,TextWrapping=TextWrapping.Wrap};
    private void Btn(StackPanel box,string label,bool enabled,Func<Task> callback){
        var b=new Button(){Content=label,IsEnabled=enabled};b.Click+=async(_,_)=>await Run(callback);box.Children.Add(b);
    }
    private async Task Run(Func<Task> action) {
        if(busy)return;
        busy=true;work.IsHitTestVisible=false;browser.IsHitTestVisible=false;refresh.IsEnabled=false;
        try{await action();}
        catch(OperationCanceledException){status.Text="操作已取消或超时；请刷新核对。";}
        catch(System.Text.Json.JsonException){status.Text="后端返回格式或操作回执不一致；请刷新核对。";}
        catch(InvalidOperationException e){status.Text=e.Message;}
        catch(Exception){status.Text="操作未确认；请刷新核对。";}
        finally{busy=false;work.IsHitTestVisible=true;browser.IsHitTestVisible=true;refresh.IsEnabled=true;}
    }
    internal async Task AssertSynthetic(){
        var api=Reader();if(!api.IsSyntheticParity)throw new InvalidOperationException();
        await Load();await Change(DavOp.Register,@"C:\Synthetic");
        var id=latest!.Mounts.Single().Id;
        await Change(DavOp.Start,id);await Change(DavOp.Restart,id);await Browse(id,Array.Empty<string>());
        if(browser.Children.Count!=2||!latest!.Mounts.Single().Sharing)throw new InvalidOperationException("fixture DAV browse");
        var dest=System.IO.Path.Combine(AppContext.BaseDirectory,"fixture-"+Guid.NewGuid().ToString("N")+".bin");
        await api.DownloadDavAsync(id,new[]{"sample.bin"},3,dest,CancellationToken.None);
        if(!System.IO.File.ReadAllBytes(dest).SequenceEqual(new byte[]{3,2,1}))throw new InvalidOperationException("fixture DAV bytes");
        await Change(DavOp.Pause,id);if(latest!.Mounts.Single().Sharing)throw new InvalidOperationException();
        await Change(DavOp.Unregister,id);if(latest!.Mounts.Length!=0)throw new InvalidOperationException();
        expander.IsExpanded=true;
    }
    private async Task Load(){
        latest=null;register.IsEnabled=false;browser.Children.Clear();
        while(work.Children.Count>1)work.Children.RemoveAt(1);
        status.Text="正在读取目录登记…";
        using var cts=new CancellationTokenSource(TimeSpan.FromSeconds(20));
        latest=await Reader().ReadDavAsync(cts.Token);loaded=true;
        if(latest==null){status.Text="当前后端未提供 WebDAV 目录登记。";return;}
        register.IsEnabled=latest.DirectoryPolicyReady;
        status.Text=(!latest.DirectoryPolicyReady?"尚未配置批准目录策略；不能登记。":
            latest.TransportReady?"共享传输可用。":"共享传输未就绪；不要把登记当作共享成功。")
            +(!latest.ControlsReady?" 后端未提供目录生命周期控制。":"");
        foreach(var mount in latest.Mounts){
            var row=new StackPanel(){Spacing=5};
            row.Children.Add(Text(mount.Path));
            row.Children.Add(Text("共享："+(mount.Sharing?"已确认":"未确认")+"；工作进程："+(mount.WorkerReady==true?"运行中":mount.WorkerReady==false?"未运行":"未知")));
            var actions=new StackPanel(){Orientation=Orientation.Horizontal,Spacing=5};
            Btn(actions,"启动",latest.ControlsReady&&mount.WorkerReady==false,()=>Change(DavOp.Start,mount.Id));
            Btn(actions,"暂停",latest.ControlsReady&&mount.WorkerReady==true,()=>Change(DavOp.Pause,mount.Id));
            Btn(actions,"重启",latest.ControlsReady&&mount.WorkerReady==true,()=>Change(DavOp.Restart,mount.Id));
            Btn(actions,"浏览",mount.Sharing,()=>Browse(mount.Id,Array.Empty<string>()));
            Btn(actions,"移除登记",latest.DirectoryPolicyReady,async()=>{
                var d=new ContentDialog(){XamlRoot=root.XamlRoot,Title="移除目录登记",Content="仅移除 WD 登记："+mount.Path,PrimaryButtonText="移除",CloseButtonText="取消",DefaultButton=ContentDialogButton.Close};
                if(await d.ShowAsync()==ContentDialogResult.Primary)await Change(DavOp.Unregister,mount.Id);
            });
            row.Children.Add(new ScrollViewer{Content=actions,HorizontalScrollMode=ScrollMode.Enabled,HorizontalScrollBarVisibility=ScrollBarVisibility.Auto,VerticalScrollMode=ScrollMode.Disabled});work.Children.Add(row);
        }
    }
    private async Task Change(DavOp op,string input){
        // Discard possibly stale browser/results before mutation; no automatic replay.
        browser.Children.Clear();using var cts=new CancellationTokenSource(TimeSpan.FromSeconds(20));
        await Reader().ChangeDavAsync(op,input,cts.Token);await Load();
    }
    private async Task Browse(string id,string[] parts){
        browser.Children.Clear();using var cts=new CancellationTokenSource(TimeSpan.FromSeconds(20));
        var directory=await Reader().BrowseDavAsync(id,parts,cts.Token);
        browser.Children.Add(Text("目录：/"+string.Join("/",parts)+(directory.Truncated?"（仅显示前 512 项）":"")));
        if(parts.Length>0)Btn(browser,"上一级",true,()=>Browse(id,parts.Take(parts.Length-1).ToArray()));
        foreach(var entry in directory.Entries){
            var dest=parts.Append(entry.Name).ToArray();
            Btn(browser,entry.Directory?"目录  "+entry.Name:"下载  "+entry.Name+" ("+entry.Bytes+" B)",true,
                entry.Directory?()=>Browse(id,dest):()=>Save(id,dest,entry.Bytes!.Value));
        }
        if(directory.Entries.Length==0)browser.Children.Add(Text("此目录没有可显示的条目。"));
    }
    private async Task Save(string id,string[] parts,long bytes){
        var picker=new FileSavePicker(){SuggestedFileName=System.IO.Path.GetFileNameWithoutExtension(parts[^1])};
        string ext=System.IO.Path.GetExtension(parts[^1]);
        // FileSavePicker requires a file type choice; preserve real extension or allow all.
        picker.FileTypeChoices.Add("文件",new List<string>{string.IsNullOrEmpty(ext)?".*":ext});
        WinRT.Interop.InitializeWithWindow.Initialize(picker,hwnd());
        var chosen=await picker.PickSaveFileAsync();
        if(chosen==null)return;
        using var cts=new CancellationTokenSource(TimeSpan.FromMinutes(10));
        await Reader().DownloadDavAsync(id,parts,bytes,chosen.Path,cts.Token);
        status.Text="下载完成，字节数已核对。";
    }
}

