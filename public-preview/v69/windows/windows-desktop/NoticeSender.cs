using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using System;
using System.Linq;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace WatchingDot;

public sealed partial class MainWindow
{
    private record Template(string kind,string label,string title,string body,bool ongoing);

    private Payload? runningNotice;
    private static long Unix() => DateTimeOffset.UtcNow.ToUnixTimeSeconds();
    private static Template[] Templates()
    {
        using var stream=typeof(MainWindow).Assembly.GetManifestResourceStream("wd-notices.json")!;
        return JsonSerializer.Deserialize<Template[]>(stream)!;
    }

    private Task<string> Deliver(Payload p,CancellationToken ct)
    {
        if(capture)throw new InvalidOperationException();
        return DesktopNotices.Deliver(session,p,ct);
    }

    private async void OpenNotice(object sender,RoutedEventArgs args) => await NoticeDialog();
    private async Task NoticeDialog(Func<FrameworkElement,Task>? inspect=null)
    {
        if(runningNotice!=null && Unix()-runningNotice.issued>48)runningNotice=null;
        var templates=Templates();
        var picker=new ComboBox { Header="通知模板",ItemsSource=templates.Select(t=>t.label).ToArray(),SelectedIndex=Array.FindIndex(templates,t=>t.kind==(runningNotice?.kind??"short")) };
        var title=new TextBox { Header="标题",MaxLength=80 };
        var body=new TextBox { Header="正文或授权任务",AcceptsReturn=true,TextWrapping=TextWrapping.Wrap,MaxHeight=110 };
        var code=new TextBox { Header="手机单次通知会话码",MaxLength=32 };
        var photo=new TextBox { Header="已发送的会话图片文件 ID",MaxLength=64 };
        var progress=new Slider { Header="进度 (%)",Minimum=0,Maximum=100,StepFrequency=1 };
        var quiet=new CheckBox { Content="静音" };
        var sample=new TextBlock { TextWrapping=TextWrapping.Wrap };
        var result=new TextBlock { TextWrapping=TextWrapping.Wrap };
        var buttons=new StackPanel { Orientation=Orientation.Horizontal,Spacing=8 };
        var panel=new StackPanel { Padding=new Thickness(12), Spacing=10,Children={picker,title,body,code,photo,progress,quiet,sample,buttons,result} };
        var dialog=new ContentDialog { XamlRoot=Surface.XamlRoot,Title="发送 WD 通知",Content=new ScrollViewer{Content=panel,MaxHeight=530},CloseButtonText="关闭" };
        Template Current()=>templates[picker.SelectedIndex];
        void Preview(){
            var k=Current().kind;
            sample.Text="Watching Dot Public Preview · 电脑 → 手机 · "+(quiet.IsChecked==true?"静音":"按系统设置")+" · 发送时刻\n"+title.Text+"\n"+body.Text+
                (k=="progress"?" · "+(int)progress.Value+"%":k is "live" or "qa"?"\n提升待设备回执，未提升时常驻，45 秒无更新即撤销。":k=="open"?"\n打开 WD":"");
        }
        bool busy=false;
        void Controls(){
            var active=runningNotice!=null;
            picker.IsEnabled=quiet.IsEnabled=code.IsEnabled=!active;
            buttons.Children.Clear();
            foreach(var pair in new[]{("begin","发送通知"),("update","更新"),("end","结束"),("cancel","取消"),("fail","失败")}){
                if((pair.Item1=="begin")==active)continue;
                var button=new Button{Content=pair.Item2};
                buttons.Children.Add(button);
                button.Click+=async (_,_)=>{
                    if(busy)return;
                    var t=Current();
                    if(string.IsNullOrWhiteSpace(title.Text)||string.IsNullOrWhiteSpace(body.Text)||
                        (t.kind=="live"&&!Regex.IsMatch(code.Text,@"\A[a-f0-9]{32}\z"))||
                        (t.kind=="picture"&&!Regex.IsMatch(photo.Text,@"\A[a-f0-9]{64}\z"))){
                        result.Text="请核对标题、正文和模板参数。";return;
                    }
                    var p=new Payload(t.kind,runningNotice?.sid??(t.kind=="live"?code.Text:Guid.NewGuid().ToString("N")),(runningNotice?.rev??0)+1,pair.Item1,Unix(),title.Text,body.Text,quiet.IsChecked==true,t.kind=="progress"?(int)progress.Value:-1,t.kind=="picture"?photo.Text:"");
                    busy=true;panel.IsHitTestVisible=false;panel.AllowFocusOnInteraction=false;buttons.IsHitTestVisible=false;
                    result.Text="等待已配对设备的系统通知回执…";
                    try{
                        using var timeout=new CancellationTokenSource(TimeSpan.FromSeconds(25));
                        var state=await Deliver(p,timeout.Token);
                        runningNotice=t.ongoing && state!="已撤销"?p:null;
                        result.Text="设备回执 · "+state;
                        Controls();
                        body.IsReadOnly=t.kind=="qa" || (t.kind=="live" && runningNotice!=null);
                    }catch{result.Text="未确认发布。请检查Big 会话和指定配对，禁止开始主屏操作。";}
                    finally{busy=false;panel.IsHitTestVisible=true;panel.AllowFocusOnInteraction=true;buttons.IsHitTestVisible=true;}
                };
            }
        }
        void Change(){
            var t=Current();
            title.Text=runningNotice?.title??t.title;body.Text=runningNotice?.body??t.body;
            title.IsReadOnly=t.kind is "qa" or "live" or "chat";
            body.IsReadOnly=t.kind=="qa" || (t.kind=="live" && runningNotice!=null);
            body.MaxLength=t.kind=="long"?4000:320;
            photo.Visibility=t.kind=="picture"?Visibility.Visible:Visibility.Collapsed;
            code.Visibility=t.kind=="live"?Visibility.Visible:Visibility.Collapsed;
            progress.Visibility=t.kind=="progress"?Visibility.Visible:Visibility.Collapsed;
            code.Text=runningNotice?.sid??"";quiet.IsChecked=runningNotice?.silent??false;progress.Value=Math.Max(0,runningNotice?.progress??0);
            result.Text="";Controls();Preview();
        }
        picker.SelectionChanged+=(_,_)=>Change();
        title.TextChanged+=(_,_)=>Preview();body.TextChanged+=(_,_)=>Preview();
        progress.ValueChanged+=(_,_)=>Preview();quiet.Click+=(_,_)=>Preview();
        dialog.Closing+=(_,e)=>e.Cancel=busy;
        Change();
        if(inspect!=null){
            dialog.RequestedTheme=ElementTheme.Light;
            panel.RequestedTheme=ElementTheme.Light;
            panel.Background=new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.White);
        }
        var shown=dialog.ShowAsync();
        if(inspect!=null){
            try {
                await Task.Delay(400);
                picker.SelectedIndex=Array.FindIndex(templates,t=>t.kind=="progress");
                progress.Value=65;
                await Task.Delay(200);
                if(!sample.Text.Contains("65%"))throw new InvalidOperationException();
                await inspect(panel);
            } finally { dialog.Hide(); }
        }
        await shown;
    }
}
