using System;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace WatchingDot;

internal sealed class NativeProxyPanel:StackPanel
{
    private readonly NativeProxyApi api;
    private readonly CancellationTokenSource lifetime=new();
    private readonly StackPanel rows=new(){Spacing=6};
    private readonly TextBlock message=new(){TextWrapping=TextWrapping.Wrap};
    private readonly TextBlock config=new(){TextWrapping=TextWrapping.Wrap};
    private readonly TextBox label=new(){PlaceholderText="Key 名称",MaxLength=64};
    private bool busy; private readonly NativeProxyMeterPanel meter; internal bool IsBusy=>busy||meter.IsBusy;
    internal NativeProxyPanel(BigMessages session):this(NativeProxyApi.Attach(session)){}
    internal NativeProxyPanel(NativeProxyApi api)
    {
        this.api=api;Spacing=8;meter=new NativeProxyMeterPanel(api,lifetime.Token);
        Children.Add(new TextBlock{Text="Codex Proxy",FontSize=20});
        Children.Add(message);Children.Add(config);
        Children.Add(Button("刷新配置及 Key",Refresh));
        Children.Add(new Expander{Header="用量统计",Content=meter,HorizontalAlignment=HorizontalAlignment.Stretch,HorizontalContentAlignment=HorizontalAlignment.Stretch});
        Children.Add(label);
        Children.Add(Button("创建 Key",async()=>{
            if(!await Confirm("创建 Key？","新 Key 仅在本机对话框显示一次。没有授权的接收者不应取得 Key。"))return;
            var secret=await api.Create(label.Text,lifetime.Token);
            if(lifetime.IsCancellationRequested)return;
            var field=new TextBox{Text=secret,IsReadOnly=true};
            try{await new ContentDialog{Title="新 Key · 关闭后不再显示",Content=field,CloseButtonText="关闭",XamlRoot=XamlRoot}.ShowAsync();}
            finally{field.Text="";secret="";}
            label.Text="";
            await Refresh();
        }));
        Children.Add(rows);
        var audit=new StackPanel{Spacing=6};
        var enabled=new ToggleSwitch{Header="请求内容记录",IsEnabled=false};
        var days=new NumberBox{Header="保留天数",Minimum=1,Maximum=90,Value=7,IsEnabled=false};
        var save=Button("保存全局记录设置",async()=>{
            if(!enabled.IsEnabled||!double.IsFinite(days.Value)||days.Value!=Math.Truncate(days.Value))return;
            await api.SetDefaultAudit(enabled.IsOn,(int)days.Value,lifetime.Token);message.Text="已保存";
        });save.IsEnabled=false;
        audit.Children.Add(Button("读取请求记录设置",async()=>{
            var value=await api.AuditSettings(lifetime.Token);var defaults=value.GetProperty("default");
            enabled.IsOn=defaults.GetProperty("enabled").GetBoolean();days.Value=defaults.GetProperty("days").GetInt32();enabled.IsEnabled=days.IsEnabled=save.IsEnabled=true;
        }));audit.Children.Add(enabled);audit.Children.Add(days);audit.Children.Add(save);
        Children.Add(new Expander{Header="请求记录设置",Content=audit,HorizontalAlignment=HorizontalAlignment.Stretch});
        Unloaded+=(_,_)=>lifetime.Cancel();
    }
    private Button Button(string title,Func<Task> action){
        var b=new Button{Content=title};
        b.Click+=async(_,_)=>{
            if(IsBusy||lifetime.IsCancellationRequested)return;
            busy=true;b.IsEnabled=false;message.Text="";
            try{await action();}
            catch(OperationCanceledException){}
            catch(System.Net.Http.HttpRequestException e)when(e.StatusCode is System.Net.HttpStatusCode.Forbidden or System.Net.HttpStatusCode.Unauthorized){message.Text="Big 拒绝访问，未确认任何变更。";}
            catch{message.Text="操作结果未确认，请刷新核对后再重试。";}
            finally{busy=false;b.IsEnabled=true;}
        };
        return b;
    }
    private async Task<bool> Confirm(string title,string detail)
      =>await new ContentDialog{Title=title,Content=detail,PrimaryButtonText="确认",CloseButtonText="取消",DefaultButton=ContentDialogButton.Close,XamlRoot=XamlRoot}.ShowAsync()==ContentDialogResult.Primary;
    private async Task Refresh(){
        var s=await api.Read(lifetime.Token);
        if(lifetime.IsCancellationRequested)return;
        meter.Inventory(s);
        config.Text=$"默认模型：{s.Model} · {s.Runtime}\n模型档位："+string.Join("、",Array.ConvertAll(s.Models,m=>$"{m}：{s.Effort(m)}"));
        rows.Children.Clear();
        foreach(var k in s.Keys){
            var line=new StackPanel{Spacing=4};
            line.Children.Add(new TextBlock{Text=$"{k.Label} · {(k.Enabled?"启用":"停用")} · 请求 {k.Requests} · 失败 {k.Failed}",TextWrapping=TextWrapping.Wrap});
            if(k.CreatedAt!=null)line.Children.Add(new TextBlock{Text="创建时间："+k.CreatedAt});
            if(k.Enabled&&k.Revealable){
                line.Children.Add(Button("显示 Key",async()=>{
                    var secret=await api.Reveal(k,lifetime.Token);var field=new TextBox{Text=secret,IsReadOnly=true};
                    try{await new ContentDialog{Title="Key",Content=field,CloseButtonText="关闭",XamlRoot=XamlRoot}.ShowAsync();}
                    finally{field.Text="";secret="";}
                }));
                line.Children.Add(Button("复制 Key",async()=>{
                    var secret=await api.Reveal(k,lifetime.Token);var data=new Windows.ApplicationModel.DataTransfer.DataPackage();
                    data.SetText(secret);Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);secret="";message.Text="已复制 Key";
                }));
            }
            var edit=new TextBox{Text=k.Label,MaxLength=64,Header="Key 名称"};
            line.Children.Add(edit);
            line.Children.Add(Button("改名",async()=>{await api.Rename(k,edit.Text,lifetime.Token);await Refresh();}));
            line.Children.Add(Button(k.Enabled?"停用":"启用",async()=>{
                if(!await Confirm(k.Enabled?"停用 Key？":"启用 Key？",k.Label))return;
                await api.Enable(k,!k.Enabled,lifetime.Token);await Refresh();
            }));
            if(!k.Enabled)line.Children.Add(Button("永久删除",async()=>{
                if(!await Confirm("永久删除此 Key？","删除不能撤销。"+k.Label))return;
                await api.Delete(k,lifetime.Token);await Refresh();
            }));
            rows.Children.Add(line);
        }
    }
}


