using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Storage.Pickers;
using Windows.Storage.Streams;
namespace WatchingDot;
internal sealed class NativeDevicePanel
{
    private readonly Func<BigMessages?> reader;
    private readonly Func<nint> hwnd;
    private readonly StackPanel root=new(){Spacing=14};
    private readonly List<DeviceCard> cards=new();
    internal FrameworkElement View=>root;
    private readonly NativeClipboardPanel clipboard;
    private readonly NativeDirectPanel? transfer;
    internal NativeDevicePanel(Func<BigMessages?> reader,Func<nint> hwnd,DesktopSession? owner=null){
        this.reader=reader;this.hwnd=hwnd;
        clipboard=new NativeClipboardPanel(reader,hwnd);
        root.Children.Add(clipboard.View);
        if(owner!=null && Environment.GetEnvironmentVariable("WD_DIRECT_PRIVATE_FIXTURE")=="1"){
            transfer=new NativeDirectPanel(owner,hwnd);
            root.Children.Add(transfer.View);
        }
        if(transfer!=null){
            var direct=new Button{Content="查看直传申请",MinHeight=36};
            NativePanelTheme.Attach(direct);direct.Click+=async (_,_)=>await ReviewAsync();
            root.Children.Add(direct);root.Children.Add(requests);
        }
        foreach(var (id,name) in new[]{("flip","Flip 2"),("tv","雷鸟电视"),("zte","中兴手机")}){
            var c=new DeviceCard(id,name,reader,hwnd);cards.Add(c);root.Children.Add(c.View);
        }
    }
    private readonly StackPanel requests=new(){Spacing=8};
    private CancellationTokenSource? reviewing;
    private async Task ReviewAsync(object? decision=null){
        if(reviewing!=null)return;
        using var current=new CancellationTokenSource(TimeSpan.FromSeconds(12));
        reviewing=current;
        requests.Children.Clear();
        try{
            var session=reader() is {IsDirectFixture:true} source?source:throw new InvalidOperationException();
            var tickets=await session.DirectRequests(current.Token,decision);
            if(current.IsCancellationRequested || reader()!=session)return;
            if(tickets.GetArrayLength()==0)requests.Children.Add(new TextBlock{Text="暂无申请"});
            foreach(var t in tickets.EnumerateArray()){
                var id=t.GetProperty("id").GetString();
                var device=t.GetProperty("device").GetString();
                var intent=t.GetProperty("intent").Clone();
                var approved=t.GetProperty("approved").GetBoolean();
                var action=intent.GetProperty("upload").GetBoolean()?"发往 Big":"从 Big 接收";
                var detail=new StackPanel{Spacing=6};
                detail.Children.Add(new TextBlock{TextWrapping=TextWrapping.Wrap,IsTextSelectionEnabled=true,
                    Text=$"证书 {intent.GetProperty("certificate")}\n清单 {intent.GetProperty("manifest")}"});
                void Add(string label,bool allow){
                    var b=new Button{Content=label,MinHeight=36};
                    NativePanelTheme.Attach(b);b.Click+=async (_,_)=>await ReviewAsync(new{id,device,intent,allow});
                    detail.Children.Add(b);
                }
                if(!approved)Add("允许本次",true);
                Add(approved?"撤销":"拒绝",false);
                requests.Children.Add(new Expander{Header=$"{device} · {action} · {intent.GetProperty("entries")} 项 · {intent.GetProperty("bytes")} B · {(approved?"已授权":"等待确认")}",Content=detail});
            }
        }catch(Exception){
            if(!current.IsCancellationRequested)
                requests.Children.Add(new TextBlock{Text="未确认直传状态，请重新查看"});
        }finally{reviewing=null;}
    }
    internal async Task AssertSynthetic(){foreach(var c in cards)await c.AssertSynthetic();}
    internal Task Shutdown=>transfer?.Shutdown??Task.CompletedTask;
    internal void Activate(){clipboard.Activate();foreach(var c in cards)c.Activate();}
    internal void Close(){transfer?.Close();clipboard.Close();reviewing?.Cancel();requests.Children.Clear();foreach(var c in cards)c.Close();}
    private sealed class DeviceCard
    {
        private readonly string id,name;
        private readonly Func<BigMessages?> reader;
        private readonly Func<nint> hwnd;
        private readonly StackPanel box=new(){Spacing=10,Padding=new Thickness(14)};
        private readonly TextBlock info=new(){Text="尚未连接",TextWrapping=TextWrapping.Wrap};
        private readonly TextBlock output=new(){TextWrapping=TextWrapping.Wrap,IsTextSelectionEnabled=true};
        private readonly Image frame=new(){MaxHeight=420,Stretch=Microsoft.UI.Xaml.Media.Stretch.Uniform};
        private readonly StackPanel files=new(){Spacing=5};
        private readonly Microsoft.UI.Dispatching.DispatcherQueueTimer timer;
        private bool busy,virtualOwned,physicalOwned,active;
        private long expiry,generation;
        private string root="",folder="";
        private string Physical=>"api/"+id+(id=="flip"?"/primary":"/remote");
        private const string Virtual="api/flip/virtual";
        internal FrameworkElement View=>new Border{CornerRadius=new CornerRadius(16),BorderThickness=new Thickness(1),BorderBrush=new Microsoft.UI.Xaml.Media.SolidColorBrush(Windows.UI.Color.FromArgb(50,127,127,127)),Child=box};
        private BigMessages Api()=>reader()??throw new InvalidOperationException("尚未连接 Big");
        private static Dictionary<string,string> Form(params (string,string)[] fields)=>fields.ToDictionary(x=>x.Item1,x=>x.Item2);
        private static string Field(JsonElement j,string p)=>j.ValueKind==JsonValueKind.Object&&j.TryGetProperty(p,out var v)&&v.ValueKind!=JsonValueKind.Null?v.ToString():"";
        internal DeviceCard(string id,string name,Func<BigMessages?> reader,Func<nint> hwnd){
            this.id=id;this.name=name;this.reader=reader;this.hwnd=hwnd;
            timer=Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread().CreateTimer();timer.Interval=TimeSpan.FromMilliseconds(1600);timer.Tick+=async(_,_)=>{if(virtualOwned&&!busy)await Run(VirtualFrame);else if(physicalOwned&&DateTimeOffset.UtcNow.ToUnixTimeMilliseconds()>expiry){physicalOwned=false;frame.Source=null;timer.Stop();info.Text="屏幕授权已结束";}};
            box.Children.Add(new TextBlock{Text=name,FontSize=20,FontWeight=Microsoft.UI.Text.FontWeights.SemiBold});box.Children.Add(info);
            box.Children.Add(Btn("连接设备",async()=>{var j=await Api().DeviceJson("api/"+id+"/reconnect",Form(),CancellationToken.None);info.Text=Field(j,"online").Equals("True",StringComparison.OrdinalIgnoreCase)?"已连接 · Android "+Field(j,"android"):Field(j,"reason");}));
            var diag=new StackPanel{Spacing=6};
            var choices=new ComboBox{Header="ADB 只读检查",HorizontalAlignment=HorizontalAlignment.Stretch};NativePanelTheme.Attach(choices);
            foreach(var (v,l) in new[]{("version","安卓版本"),("display","屏幕分辨率"),("uptime","运行时间"),("storage","共享存储"),("power","电源状态"),("display-density","屏幕密度"),("build","系统构建号"),("battery","电池状态")}.Where(x=>id=="flip"||x.Item1 is not ("display-density" or "build" or "battery")))choices.Items.Add(new ComboBoxItem{Content=l,Tag=v});
            choices.SelectedIndex=0;diag.Children.Add(choices);diag.Children.Add(Btn("运行检查",async()=>{var j=await Api().DeviceJson("api/"+id+"/diagnostics",Form(("command",(string)((ComboBoxItem)choices.SelectedItem).Tag)),CancellationToken.None);output.Text=Field(j,"output");}));diag.Children.Add(output);box.Children.Add(NativePanelTheme.Attach(new Expander{Header="ADB 检查",Content=diag,HorizontalAlignment=HorizontalAlignment.Stretch,HorizontalContentAlignment=HorizontalAlignment.Stretch}));
            var screen=new StackPanel{Spacing=8};
            if(id=="flip"){
                var app=new ComboBox{Header="虚拟屏应用"};NativePanelTheme.Attach(app);foreach(var a in new[]{"Calculator","Clock","Compass"})app.Items.Add(a);app.SelectedIndex=0;screen.Children.Add(app);
                screen.Children.Add(Btn("检查 Agent-VScreen",async()=>{var j=await Api().DeviceJson(Virtual+"/check",Form(),CancellationToken.None);info.Text=Field(j,"reason");}));
                screen.Children.Add(Btn("开启虚拟屏",async()=>{if(physicalOwned||virtualOwned)return;var epoch=generation;var j=await Api().DeviceJson(Virtual+"/start",Form(("app",(string)app.SelectedItem)),CancellationToken.None);if(Field(j,"state")!="starting")throw new IOException();if(!active||epoch!=generation){await Api().DeviceJson(Virtual+"/close",Form(),CancellationToken.None);return;}virtualOwned=true;info.Text="正在创建虚拟屏";timer.Start();}));
                screen.Children.Add(Btn("关闭虚拟屏",async()=>{if(virtualOwned){await Api().DeviceJson(Virtual+"/close",Form(),CancellationToken.None);virtualOwned=false;frame.Source=null;timer.Stop();}}));
            }
            screen.Children.Add(Btn("查看主屏画面",async()=>{if(virtualOwned)return;var epoch=generation;if(await new ContentDialog{Title="读取主屏画面？",Content=$"仅查看 {name} 当前屏幕，本次授权 {(id=="flip"?60:90)} 秒。",PrimaryButtonText="查看",CloseButtonText="取消",DefaultButton=ContentDialogButton.Close,XamlRoot=box.XamlRoot}.ShowAsync()!=ContentDialogResult.Primary)return;
                if(!active||epoch!=generation)return;var j=await Api().DeviceJson(Physical+"/enable",Form(("consent",id=="flip"?"main-display-60s":id+"-primary-90s")),CancellationToken.None);expiry=j.GetProperty("expires").GetInt64();if(!active||epoch!=generation){await Api().DeviceJson(Physical+"/close",Form(),CancellationToken.None);return;}physicalOwned=true;timer.Start();await SetFrame(await Api().DeviceFrame(Physical+"/frame",CancellationToken.None));}));
            screen.Children.Add(Btn("刷新主屏画面",async()=>{if(physicalOwned)await SetFrame(await Api().DeviceFrame(Physical+"/frame",CancellationToken.None));}));
            screen.Children.Add(Btn("关闭主屏画面",async()=>{if(physicalOwned){await Api().DeviceJson(Physical+"/close",Form(),CancellationToken.None);physicalOwned=false;timer.Stop();frame.Source=null;}}));
            screen.Children.Add(frame);box.Children.Add(NativePanelTheme.Attach(new Expander{Header="屏幕",Content=screen,HorizontalAlignment=HorizontalAlignment.Stretch,HorizontalContentAlignment=HorizontalAlignment.Stretch}));
            var f=new StackPanel{Spacing=6};f.Children.Add(Btn("浏览共享目录",Roots));f.Children.Add(files);box.Children.Add(NativePanelTheme.Attach(new Expander{Header="文件",Content=f,HorizontalAlignment=HorizontalAlignment.Stretch,HorizontalContentAlignment=HorizontalAlignment.Stretch}));
        }
        private Button Btn(string title,Func<Task> f){var b=new Button{Content=title,MinHeight=40,CornerRadius=new CornerRadius(10)};NativePanelTheme.Attach(b);b.Click+=async(_,_)=>{b.IsEnabled=false;try{await Run(f);}finally{b.IsEnabled=true;}};return b;}
        private async Task Run(Func<Task> f){if(busy||!active)return;busy=true;try{await f();}catch{info.Text="Big 未确认操作结果，请刷新检查。";}finally{busy=false;}}
        private async Task SetFrame(byte[] bytes){
            if(!virtualOwned&&!physicalOwned)return;using var stream=new InMemoryRandomAccessStream();using var writer=new DataWriter(stream);
            writer.WriteBytes(bytes);await writer.StoreAsync();await writer.FlushAsync();writer.DetachStream();stream.Seek(0);var bitmap=new BitmapImage{DecodePixelWidth=1000};await bitmap.SetSourceAsync(stream);if(active&&(virtualOwned||physicalOwned))frame.Source=bitmap;
        }
        private async Task VirtualFrame(){
            var j=await Api().DeviceJson(Virtual+"/state",null,CancellationToken.None);if(!virtualOwned)return;
            if(Field(j,"state")=="live"&&j.TryGetProperty("tick",out var tick)&&j.TryGetProperty("sequence",out var seq)){
                var b=await Api().DeviceFrame(Virtual+"/frame?tick="+tick.GetInt64()+"&sequence="+seq.GetInt64(),CancellationToken.None);await SetFrame(b);info.Text="虚拟屏正在显示";
            }else if(Field(j,"state")=="starting")info.Text="正在创建虚拟屏";else{virtualOwned=false;timer.Stop();frame.Source=null;info.Text=Field(j,"reason");}
        }
        internal async Task AssertSynthetic(){
            var api=Api();if(!api.IsSyntheticParity)throw new IOException();
            var ct=CancellationToken.None;
            var conn=await api.DeviceJson("api/"+id+"/reconnect",Form(),ct);
            if(!conn.GetProperty("online").GetBoolean())throw new IOException();
            foreach(var cmd in new[]{"version","display","uptime","storage","power","display-density","build","battery"}.Take(id=="flip"?8:5)){
                output.Text=Field(await api.DeviceJson("api/"+id+"/diagnostics",Form(("command",cmd)),ct),"output");
                if(output.Text!="fixture-ok")throw new IOException();
            }
            await Roots();if(files.Children.Count!=3)throw new IOException();
            root="Download";await List();if(files.Children.Count!=4)throw new IOException();
            var data=new byte[]{1,2,3};
            await api.DeviceJson(PathFor("upload","sample.bin")+"&overwrite=0",null,ct,data);
            if(!(await api.DeviceDownload(PathFor("download","sample.bin"),ct)).SequenceEqual(data))throw new IOException();
            if(id=="flip"){
                await api.DeviceJson(Virtual+"/check",Form(),ct);
                await api.DeviceJson(Virtual+"/start",Form(("app","Calculator")),ct);
                virtualOwned=true;await VirtualFrame();if(frame.Source==null)throw new IOException();
                await api.DeviceJson(Virtual+"/close",Form(),ct);virtualOwned=false;frame.Source=null;
            }
            await api.DeviceJson(Physical+"/enable",Form(("consent",id=="flip"?"main-display-60s":id+"-primary-90s")),ct);
            physicalOwned=true;await SetFrame(await api.DeviceFrame(Physical+"/frame",ct));
            if(frame.Source==null)throw new IOException();
            await api.DeviceJson(Physical+"/close",Form(),ct);physicalOwned=false;frame.Source=null;
            info.Text="合成数据检查通过";
        }
        internal void Activate()=>active=true;
        internal void Close(){
            generation++;active=false;timer.Stop();frame.Source=null;var v=virtualOwned;var p=physicalOwned;virtualOwned=physicalOwned=false;
            var api=reader();if(api!=null)_=CloseLease(api,v,p);
        }
        private async Task CloseLease(BigMessages api,bool v,bool p){try{if(v)await api.DeviceJson(Virtual+"/close",Form(),CancellationToken.None);}catch{}try{if(p)await api.DeviceJson(Physical+"/close",Form(),CancellationToken.None);}catch{}}
        private static bool Segment(string s)=>s.Length is >0 and <=180&&!s.StartsWith(".")&&s==s.Trim()&&s.All(c=>!char.IsControl(c)&&c!='/'&&c!='\\');
        private string PathFor(string op,string? filename=null)=>"api/device-files/"+id+"/"+op+"?root="+Uri.EscapeDataString(root)+"&path="+Uri.EscapeDataString(folder)+(filename==null?"":"&name="+Uri.EscapeDataString(filename));
        private async Task Roots(){var j=await Api().DeviceJson("api/device-files/"+id+"/status",null,CancellationToken.None);files.Children.Clear();foreach(var (v,l) in new[]{("Download","下载"),("Documents","文档"),("Pictures","图片")})if(j.GetProperty("roots").TryGetProperty(v,out _))files.Children.Add(Btn(l,async()=>{root=v;folder="";await List();}));}
        private async Task List(){
            var j=await Api().DeviceJson(PathFor("list"),null,CancellationToken.None);files.Children.Clear();files.Children.Add(new TextBlock{Text=root+"/"+folder,TextWrapping=TextWrapping.Wrap});
            files.Children.Add(Btn("上一级",async()=>{if(folder.Length==0){await Roots();return;}int slash=folder.LastIndexOf('/');folder=slash<0?"":folder[..slash];await List();}));
            files.Children.Add(Btn("上传文件",async()=>{var picker=new FileOpenPicker();picker.FileTypeFilter.Add("*");WinRT.Interop.InitializeWithWindow.Initialize(picker,hwnd());var file=await picker.PickSingleFileAsync();if(file==null||!Segment(file.Name))return;var properties=await file.GetBasicPropertiesAsync();if(properties.Size>16*1024*1024)throw new IOException();var bytes=await File.ReadAllBytesAsync(file.Path);var r=await Api().DeviceJson(PathFor("upload",file.Name)+"&overwrite=0",null,CancellationToken.None,bytes);if(Field(r,"name")!=file.Name)throw new IOException();await List();}));
            foreach(var e in j.GetProperty("entries").EnumerateArray().Take(200)){var n=Field(e,"name");if(!Segment(n))continue;bool dir=e.GetProperty("directory").GetBoolean();files.Children.Add(Btn((dir?"📁 ":"↓ ")+n,async()=>{if(dir){if(folder.Split('/',StringSplitOptions.RemoveEmptyEntries).Length>=8)return;folder=folder.Length==0?n:folder+"/"+n;await List();}else{if(n.IndexOfAny(Path.GetInvalidFileNameChars())>=0)return;var picker=new FileSavePicker{SuggestedFileName=n};picker.FileTypeChoices.Add("文件",new List<string>{string.IsNullOrEmpty(Path.GetExtension(n))?".bin":Path.GetExtension(n)});WinRT.Interop.InitializeWithWindow.Initialize(picker,hwnd());var save=await picker.PickSaveFileAsync();if(save!=null)await File.WriteAllBytesAsync(save.Path,await Api().DeviceDownload(PathFor("download",n),CancellationToken.None));}}));}
        }
    }
}

