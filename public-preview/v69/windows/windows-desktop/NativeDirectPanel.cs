using System;
using System.Linq;
using System.Net.Security;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage.Pickers;

namespace WatchingDot;
internal sealed class NativeDirectPanel
{
    private readonly DesktopSession owner;
    private readonly Func<nint> hwnd;
    private readonly StackPanel view=new(){Spacing=8,AllowDrop=true};
    private readonly ComboBox devices=new(){Header="私网直传测试 · 选择已配对设备",HorizontalAlignment=HorizontalAlignment.Stretch};
    private readonly TextBlock status=new(){Text="已关闭。仅用于隔离测试数据。",TextWrapping=TextWrapping.Wrap,IsTextSelectionEnabled=true};
    private DesktopSession.DirectHost? current;
    internal Task Shutdown {get;private set;}=Task.CompletedTask;
    private bool busy;
    private int generation;
    internal FrameworkElement View=>view;
    internal NativeDirectPanel(DesktopSession owner,Func<nint> hwnd){
        this.owner=owner;this.hwnd=hwnd;
        NativePanelTheme.Attach(devices);
        view.Children.Add(devices);
        Add("刷新已配对设备",async()=>{
            if(current!=null)throw new InvalidOperationException();
            var epoch=generation;
            var reader=owner.ToolsReader is {IsDirectFixture:true} r?r:throw new InvalidOperationException();
            var rows=await reader.PairedDevicesAsync(CancellationToken.None);
            if(epoch!=generation || owner.ToolsReader!=reader)return;
            devices.Items.Clear();
            foreach(var row in rows)devices.Items.Add(new ComboBoxItem{Content=row.Label+" · "+row.Id,Tag=row.Id});
            devices.SelectedIndex=-1;
            status.Text=rows.Length==0?"无已配对设备":"请核对设备 ID，再手动开启。";
        });
        Add("开启私网直传（最多一小时）",Start);
        Add("选择文件发送（多选打包为 ZIP）",async()=>{
            var host=RequireHost();
            var picker=new FileOpenPicker();
            picker.FileTypeFilter.Add("*");
            WinRT.Interop.InitializeWithWindow.Initialize(picker,hwnd());
            var files=await picker.PickMultipleFilesAsync();
            if(files.Count>0)await Prepare(host,files.Select(x=>x.Path).ToArray());
        });
        Add("选择文件夹发送（ZIP）",async()=>{
            var host=RequireHost();
            var picker=new FolderPicker();
            picker.FileTypeFilter.Add("*");
            WinRT.Interop.InitializeWithWindow.Initialize(picker,hwnd());
            var folder=await picker.PickSingleFolderAsync();
            if(folder!=null)await Prepare(host,new[]{folder.Path});
        });
        Add("撤回待发送文件",async()=>{await RequireHost().OfferAsync(null);status.Text="已撤回待发送文件。";});
        Add("撤销配对并停止",async()=>{await RequireHost().RevokeAsync();});
        var stop=new Button{Content="停止直传并取消本次绑定"};
        NativePanelTheme.Attach(stop);
        stop.Click+=(_,_)=>Close();
        view.Children.Add(stop);
        view.Children.Add(new TextBlock{Text="可将测试文件或文件夹拖到这里，再由手机申请接收。",TextWrapping=TextWrapping.Wrap});
        view.Children.Add(status);
        view.DragOver+=(_,args)=>{
            args.AcceptedOperation=current!=null && !busy && args.DataView.Contains(StandardDataFormats.StorageItems)
                ?DataPackageOperation.Copy:DataPackageOperation.None;
        };
        view.Drop+=async(_,args)=>{
            var deferral=args.GetDeferral();
            try{
                await Run(async()=>{
                    var host=RequireHost();
                    var items=await args.DataView.GetStorageItemsAsync();
                    if(items.Count>0)await Prepare(host,items.Select(x=>x.Path).ToArray());
                });
            }finally{deferral.Complete();}
        };
    }
    private void Add(string title,Func<Task> invoke){
        var b=new Button{Content=title,MinHeight=36};
        NativePanelTheme.Attach(b);b.Click+=async(_,_)=>await Run(invoke);view.Children.Add(b);
    }
    private async Task Run(Func<Task> invoke){
        if(busy)return;
        busy=true;
        try{await invoke();}
        catch(OperationCanceledException){}
        catch(Exception){status.Text="操作未确认，请检查隔离环境、设备选择、配对和文件权限。";}
        finally{busy=false;}
    }
    private DesktopSession.DirectHost RequireHost()=>current??throw new InvalidOperationException();
    private async Task Prepare(DesktopSession.DirectHost host,string[] files){
        host.Token.ThrowIfCancellationRequested();
        var dialog=new ContentDialog{XamlRoot=view.XamlRoot,Title="确认发送测试文件",
            Content=new TextBlock{TextWrapping=TextWrapping.Wrap,
                Text=$"接收设备 {host.Device}\n已选 {files.Length} 项，文件夹包含全部子项。此操作会替换上次待发送的文件。\n"+
                    string.Join("\n",files.Take(5))},
            PrimaryButtonText="准备发送",CloseButtonText="取消",DefaultButton=ContentDialogButton.Close};
        if(await dialog.ShowAsync()!=ContentDialogResult.Primary)return;
        host.Token.ThrowIfCancellationRequested();
        status.Text="正在校验文件…";
        await host.OfferAsync(files);
        if(current==host)status.Text="已准备好，请用所选手机申请接收，再点「查看直传申请」核对。";
    }
    private Task Start(){
        if(current!=null || devices.SelectedItem is not ComboBoxItem {Tag:string device})throw new InvalidOperationException();
        var queue=view.DispatcherQueue;
        var epoch=++generation;
        Task Confirm(string nonce,SslStream tls,CancellationToken ct){
            var done=new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            if(!queue.TryEnqueue(async()=>{
                try{
                    if(epoch!=generation || current?.Device!=device)throw new OperationCanceledException();
                    await owner.ConfirmEnrollmentAsync(device,nonce,tls,view.XamlRoot,ct);
                    done.TrySetResult(true);
                }catch(Exception e){done.TrySetException(e);}
            }))throw new OperationCanceledException();
            return done.Task.WaitAsync(ct);
        }
        void Report(string message)=>queue.TryEnqueue(()=>{if(epoch==generation && current!=null)status.Text=message;});
        var host=new DesktopSession.DirectHost(owner,device,Confirm,Report);
        current=host;devices.IsEnabled=false;
        status.Text="正在核对配对状态和私网地址…";
        Shutdown=Watch(host);
        return Task.CompletedTask;
    }
    private async Task Watch(DesktopSession.DirectHost host){
        string result="已停止直传，本次绑定已结束。";
        try{await Task.Run(host.RunAsync);}
        catch(OperationCanceledException){}
        catch(Exception){result="直传开通或清理未确认，请检查隔离配置和私网连接。";}
        if(current==host){current=null;devices.IsEnabled=true;status.Text=result;}
    }
    internal void Close(){
        generation++;
        current?.Stop();
        devices.SelectedIndex=-1;
        status.Text=current==null?"已关闭":"正在停止直传…";
    }
}
