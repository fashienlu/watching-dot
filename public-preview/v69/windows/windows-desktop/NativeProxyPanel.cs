using System.Linq;
using System.Text.Json;
using System.Text.Json.Nodes;
using System;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace WatchingDot;

internal sealed class NativeProxyPanel:StackPanel
{
    private readonly NativeProxyApi api;
    private readonly TextBlock health=new(){Text="● 待检查",TextWrapping=TextWrapping.Wrap};
    private readonly TextBlock metrics=new(){TextWrapping=TextWrapping.Wrap};
    private bool healthy;
    private void Status(string label,bool ok){
        healthy=ok;health.Text="● "+label;
        var dark=ActualTheme==ElementTheme.Dark;
        health.Foreground=new Microsoft.UI.Xaml.Media.SolidColorBrush(ok?(dark?Windows.UI.Color.FromArgb(255,91,215,152):Windows.UI.Color.FromArgb(255,18,122,69)):(dark?Windows.UI.Color.FromArgb(255,166,166,174):Windows.UI.Color.FromArgb(255,102,102,110)));
    }
    private readonly CancellationTokenSource lifetime=new();
    private readonly StackPanel rows=new(){Spacing=6};
    private readonly Pivot tabs=new(){HorizontalAlignment=HorizontalAlignment.Stretch};
    private readonly TextBlock message=new(){TextWrapping=TextWrapping.Wrap};
    private readonly StackPanel settings=new(){Spacing=6};
    private readonly TextBlock config=new(){TextWrapping=TextWrapping.Wrap};
    private readonly TextBox label=new(){PlaceholderText="Key 名称",MaxLength=64};
    private bool busy; private readonly NativeProxyMeterPanel meter; private readonly NativeProxyAuditPanel auditPanel; private readonly NativeProxyIngressPanel ingress=new(); internal bool IsBusy=>busy||meter.IsBusy||auditPanel.IsBusy;
    internal NativeProxyPanel(BigMessages session):this(NativeProxyApi.Attach(session)){}
    internal NativeProxyPanel(NativeProxyApi api)
    {
        this.api=api;Spacing=8;NativePanelTheme.Attach(label);meter=new NativeProxyMeterPanel(api,lifetime.Token);
        var head=new StackPanel{Spacing=9,Padding=new Thickness(16),CornerRadius=new CornerRadius(18)};
        void Paint(){head.Background=new Microsoft.UI.Xaml.Media.SolidColorBrush(ActualTheme==ElementTheme.Dark?Windows.UI.Color.FromArgb(255,16,16,17):Microsoft.UI.Colors.White);Status(health.Text.Substring(2),healthy);}
        ActualThemeChanged+=(_,_)=>Paint();Paint();
        head.Children.Add(new TextBlock{Text="Codex Proxy",FontSize=20});
        head.Children.Add(health);head.Children.Add(metrics);head.Children.Add(Button("检查连接",Refresh));Children.Add(head);
        auditPanel=new NativeProxyAuditPanel(api,lifetime.Token);
        Children.Add(message);

        var keysLayout=new StackPanel{Spacing=12,Padding=new Thickness(0,8,0,12)};


        keysLayout.Children.Add(Button("＋ 创建 Key",async()=>{
            label.Text="";
            var dialog=new ContentDialog{Title="创建 Key",Content=label,PrimaryButtonText="创建",CloseButtonText="取消",XamlRoot=XamlRoot};
            dialog.PrimaryButtonClick+=(_,args)=>args.Cancel=string.IsNullOrWhiteSpace(label.Text);
            try{if(await dialog.ShowAsync()!=ContentDialogResult.Primary)return;}finally{dialog.Content=null;}
            var secret=await api.Create(label.Text,lifetime.Token);
            if(lifetime.IsCancellationRequested)return;
            var field=new TextBox{Text=secret,IsReadOnly=true};
            try{await new ContentDialog{Title="新 Key · 关闭后不再显示",Content=field,CloseButtonText="关闭",XamlRoot=XamlRoot}.ShowAsync();}
            finally{field.Text="";secret="";}
            label.Text="";
            await Refresh();
        }));
        keysLayout.Children.Add(rows);
        keysLayout.Children.Add(meter);
        var apiLayout=new StackPanel{Spacing=8,Padding=new Thickness(0,8,0,12)};
        apiLayout.Children.Add(settings);apiLayout.Children.Add(config);apiLayout.Children.Add(ingress);
        tabs.Items.Add(new PivotItem{Header="Key 与用量额度",Content=keysLayout});
        tabs.Items.Add(new PivotItem{Header="逐次调用明细",Content=auditPanel.View});
        tabs.Items.Add(new PivotItem{Header="API 类型与参数",Content=apiLayout});
        tabs.SelectionChanged+=async(_,_)=>{if(tabs.SelectedIndex==1)await auditPanel.LoadOnOpen();};
        Children.Add(tabs);
        Unloaded+=(_,_)=>{foreach(var hide in masks)hide();};
        tabs.SelectionChanged+=(_,_)=>{if(tabs.SelectedIndex!=0)foreach(var hide in masks)hide();};
    }
    private readonly System.Collections.Generic.List<Action> masks=new();
    internal void Retire(){lifetime.Cancel();foreach(var hide in masks)hide();}
    private Button Button(string title,Func<Task> action){
        var b=new Button{Content=title};NativePanelTheme.Attach(b);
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
    internal async Task LoadOnExpand(){
        if(IsBusy||lifetime.IsCancellationRequested)return;
        busy=true;message.Text="";
        try{await Refresh();}
        catch(OperationCanceledException){}
        catch{message.Text="未确认代理状态；请刷新核对。";}
        finally{busy=false;}
    }
    private void RenderSettings(NativeProxySnapshot s){
        settings.Children.Clear();
        if(s.Settings is not JsonElement raw||s.Available==null||!raw.TryGetProperty("enabledModels",out var list))return;
        var enabled=list.EnumerateArray().Select(x=>x.GetString()!).ToArray();
        var effort=raw.TryGetProperty("defaultEffort",out var d)?d.GetString()!:s.Effort(s.Model);
        bool Supports(string model,string level)=>s.Capabilities is JsonElement caps&&caps.TryGetProperty(model,out var levels)
            ?levels.EnumerateArray().Any(x=>x.GetString()==level):level is "low" or "medium" or "high" or "xhigh";
        async Task Change(string field,object value){
            if(IsBusy||lifetime.IsCancellationRequested){RenderSettings(s);return;}
            busy=true;settings.IsHitTestVisible=false;
            try{
                var next=JsonNode.Parse(raw.GetRawText())!.AsObject();
                next[field]=JsonSerializer.SerializeToNode(value);
                await api.Configure(next,lifetime.Token);
                await Refresh();message.Text="";
            }catch{settings.Children.Clear();message.Text="保存未确认，请刷新。";}
            finally{busy=false;settings.IsHitTestVisible=true;}
        }
        void Choice(string title,string field,string[] values,string current,string? hint=null){
            var c=new ComboBox{Header=title,ItemsSource=values,SelectedItem=current,HorizontalAlignment=HorizontalAlignment.Stretch};
            if(hint!=null)ToolTipService.SetToolTip(c,hint);
            NativePanelTheme.Attach(c);settings.Children.Add(c);
            c.SelectionChanged+=async(_,_)=>{if(c.SelectedItem is string v&&v!=current)await Change(field,v);};
        }
        Choice("默认模型","defaultModel",enabled,s.Model);
        Choice("默认思考强度","defaultEffort",s.Efforts.Where(e=>enabled.All(m=>Supports(m,e))).ToArray(),effort);
        var modes=new StackPanel{Orientation=Orientation.Horizontal,Spacing=6};
        foreach(var mode in new[]{"pool","oneshot"}){
            var b=new Button{Content=mode.ToUpperInvariant(),IsEnabled=mode!=s.Runtime};
            ToolTipService.SetToolTip(b,mode=="pool"?"复用进程，响应更快":"每次独立启动，空闲占用更低");
            b.Click+=async(_,_)=>await Change("runtime",mode);
            modes.Children.Add(NativePanelTheme.Attach(b));
        }
        settings.Children.Add(modes);
        foreach(var m in s.Available){
            bool on=enabled.Contains(m);
            bool hidden=s.Catalog is JsonElement cat&&cat.TryGetProperty(m,out var entry)&&entry.TryGetProperty("listed",out var listed)&&listed.ValueKind==JsonValueKind.False;
            var state=m==s.Model?"服务默认":on?"已开启":"未开启";
            var box=new CheckBox{Content=new TextBlock{Text=m+" · "+state+(hidden?" · 上游隐藏":""),TextWrapping=TextWrapping.Wrap},IsChecked=on,IsEnabled=m!=s.Model&&(on||Supports(m,effort))};
            if(!box.IsEnabled)ToolTipService.SetToolTip(box,m==s.Model?"请先切换默认模型":"请先切换兼容的思考强度");
            box.Click+=async(_,_)=>await Change("enabledModels",on?enabled.Where(x=>x!=m).ToArray():enabled.Append(m).ToArray());
            if(hidden||!on)ToolTipService.SetToolTip(box,"上游隐藏表示上游目录未列出。未开启表示代理未开放。选择 ID 不会开启模型。");
            settings.Children.Add(box);
        }
    }
    internal static async Task AssertSettings(StackPanel area,Func<FrameworkElement,Task> save){
        var ct=CancellationToken.None;
        var cfg=JsonSerializer.SerializeToElement(new{defaultModel="qa-a",runtime="pool",defaultEffort="low",enabledModels=new[]{"qa-a","qa-b"},revision=7});
        int changes=0;
        var calls=new System.Collections.Generic.List<string>();
        var api=new NativeProxyApi((path,fields,_)=>{
            var op=path.Split('/').Last();calls.Add(op);
            if(op=="config"){
                cfg=JsonSerializer.Deserialize<JsonElement>(fields!["config"]);
                if(cfg.GetProperty("revision").GetInt32()!=7)throw new InvalidOperationException();
                changes++;
            }
            object result=op switch{
                "admin"=>new{config=cfg,availableModels=new[]{"qa-a","qa-b","qa-c"},supportedModels=new[]{"qa-a","qa-b"},efforts=new[]{"low","medium"},keys=new[]{new{id="legacy-default",label="Synthetic",revokedAt=(string?)null,revealable=true,createdAt="2026-12-24T12:00:00Z",usage=new{requests=1,failed=0}}}},
                "statistics"=>new{tips=true,groups=Array.Empty<int>(),accounts=Array.Empty<int>(),timeline=Array.Empty<int>(),quotaHistory=Array.Empty<int>(),observedModels=Array.Empty<int>()},
                "create-key" or "reveal-key"=>new{token="wdp_"+new string('x',43)},
                "config" or "update-key" or "delete-key"=>new{},
                _=>throw new InvalidOperationException("unexpected synthetic operation")
            };
            return Task.FromResult(JsonSerializer.SerializeToElement(result));
        });
        var panel=new NativeProxyPanel(api){Width=560};area.Children.Add(panel);
        try{
            await panel.LoadOnExpand();panel.tabs.SelectedIndex=2;await Task.Delay(300);
            if(panel.rows.Children.Count!=1||panel.settings.Children.OfType<CheckBox>().Count()!=3)throw new InvalidOperationException("model inventory");
            async Task Select(int index,string value){
                var combo=panel.settings.Children.OfType<ComboBox>().ElementAt(index);combo.SelectedItem=value;
                await Task.Delay(150);
            }
            await Select(0,"qa-b");await Select(1,"medium");var modes=panel.settings.Children.OfType<StackPanel>().Single();
            var one=new Microsoft.UI.Xaml.Automation.Peers.ButtonAutomationPeer((Button)modes.Children[1]);
            ((Microsoft.UI.Xaml.Automation.Provider.IInvokeProvider)one.GetPattern(Microsoft.UI.Xaml.Automation.Peers.PatternInterface.Invoke)).Invoke();
            await Task.Delay(250);
            var box=panel.settings.Children.OfType<CheckBox>().Last();
            var peer=new Microsoft.UI.Xaml.Automation.Peers.CheckBoxAutomationPeer(box);
            ((Microsoft.UI.Xaml.Automation.Provider.IToggleProvider)peer.GetPattern(Microsoft.UI.Xaml.Automation.Peers.PatternInterface.Toggle)).Toggle();
            await Task.Delay(200);
            if(changes!=4||cfg.GetProperty("defaultModel").GetString()!="qa-b"||cfg.GetProperty("defaultEffort").GetString()!="medium"||cfg.GetProperty("runtime").GetString()!="oneshot"||cfg.GetProperty("enabledModels").GetArrayLength()!=3)throw new InvalidOperationException("model changes "+changes);
            await save(panel.settings);
            var key=(await api.Read(ct)).Keys.Single();
            if(await api.Create("test",ct)!=await api.Reveal(key,ct))throw new InvalidOperationException();
            await api.Rename(key,"synthetic-renamed",ct);await api.Enable(key,false,ct);await api.Enable(key with{Enabled=false},true,ct);
            await api.Enable(key,false,ct);await api.Delete(key with{Enabled=false},ct);
            if(calls.Count(x=>x=="update-key")!=4||calls.Last()!="delete-key")throw new InvalidOperationException();
        }finally{panel.Retire();area.Children.Remove(panel);}
    }
    private async Task Refresh(){
        Status("检查中",false);metrics.Text="";
        var clock=System.Diagnostics.Stopwatch.StartNew();
        NativeProxySnapshot s;
        try{s=await api.Read(lifetime.Token);}catch{Status("状态未确认",false);settings.Children.Clear();ingress.Show(null,Array.Empty<string>());throw;}
        Status("管理接口正常",true);
        metrics.Text=$"管理请求耗时 {clock.ElapsedMilliseconds} ms · {DateTime.Now:HH:mm:ss}\n{s.Runtime.ToUpperInvariant()} · 已开启模型 {s.Models.Length}";
        if(lifetime.IsCancellationRequested)return;
        meter.Inventory(s);if(tabs.SelectedIndex==0)await meter.Refresh();if(lifetime.IsCancellationRequested)return;ingress.Show(s.PublicIngress,s.Models,s.Model);auditPanel.Inventory(s);
        config.Text=s.Available==null?$"默认模型：{s.Model} · {s.Runtime}":"";
        RenderSettings(s);rows.Children.Clear();masks.Clear();
        foreach(var k in s.Keys){
            var line=new StackPanel{Spacing=4};
            line.Children.Add(new TextBlock{Text=$"{k.Label} · {(k.Enabled?"启用":"停用")} · 请求 {k.Requests} · 失败 {k.Failed}",TextWrapping=TextWrapping.Wrap});
            line.Children.Add(new TextBlock{Text="创建于 "+(DateTimeOffset.TryParse(k.CreatedAt,out var created)?created.ToLocalTime().ToString("yyyy-MM-dd"):"未知")});
            if(!k.Revealable)line.Children.Add(new TextBlock{Text="不可查看"});
            if(k.Enabled&&k.Revealable){
                var mask=new TextBox{Text="********",IsReadOnly=true,MinWidth=80,MaxWidth=150};
                var strip=new StackPanel{Orientation=Orientation.Horizontal,Spacing=4};
                strip.Children.Add(mask);line.Children.Add(strip);
                void Hide()=>mask.Text="********";
                masks.Add(Hide);mask.Unloaded+=(_,_)=>Hide();
                var eye=Button("👁",async()=>{
                    if(mask.Text!="********"){Hide();return;}
                    var value=await api.Reveal(k,lifetime.Token);
                    if(mask.IsLoaded&&tabs.SelectedIndex==0&&!lifetime.IsCancellationRequested)mask.Text=value;
                });
                ToolTipService.SetToolTip(eye,"显示或隐藏 Key");
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(eye,"显示或隐藏 Key");
                strip.Children.Add(eye);
                strip.Children.Add(Button("复制",async()=>{
                    var secret=await api.Reveal(k,lifetime.Token);var data=new Windows.ApplicationModel.DataTransfer.DataPackage();
                    data.SetText(secret);Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);secret="";message.Text="已复制 Key";
                }));
            }
            var edit=new TextBox{Text=k.Label,MaxLength=64,Header="Key 名称"};NativePanelTheme.Attach(edit);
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
            if(k.Usage is System.Text.Json.JsonElement u){
                var details=new StackPanel{Spacing=4};
                foreach(var (name,field) in new[]{("调用次数","requests"),("失败次数","failed"),("中断次数","aborted"),("输入 Token","inputTokens"),("输出 Token","outputTokens"),("已报用量轮次","reportedTurns"),("最后调用","lastAt")}){
                    if(u.TryGetProperty(field,out var v))details.Children.Add(new TextBlock{Text=name+" · "+v.ToString(),TextWrapping=TextWrapping.Wrap});
                }
                if(u.TryGetProperty("endpoints",out var ep)&&ep.ValueKind==System.Text.Json.JsonValueKind.Object)
                    foreach(var item in ep.EnumerateObject()){var usage=item.Value;details.Children.Add(new TextBlock{Text=item.Name+" · "+(usage.TryGetProperty("requests",out var n)?n.ToString():"未记录")+" 次",TextWrapping=TextWrapping.Wrap});}
                line.Children.Add(new Expander{Header="查看用量",Content=details,HorizontalAlignment=HorizontalAlignment.Stretch});
            }
            line.Children.Add(Button("查看调用明细",async()=>{auditPanel.SelectKey(k.Id);tabs.SelectedIndex=1;await auditPanel.LoadOnOpen();}));
            rows.Children.Add(new Border{CornerRadius=new CornerRadius(12),Padding=new Thickness(10),BorderThickness=new Thickness(1),BorderBrush=new Microsoft.UI.Xaml.Media.SolidColorBrush(Windows.UI.Color.FromArgb(45,127,127,127)),Child=line});
        }
    }
}




