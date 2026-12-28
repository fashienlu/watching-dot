using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Storage.Streams;

namespace WatchingDot;
internal sealed class NativeProxyAuditPanel
{
    private readonly NativeProxyApi api;
    private readonly CancellationToken ct;
    private NativeProxySnapshot? snapshot;
    private readonly StackPanel root=new(){Spacing=12,Padding=new Thickness(0,8,0,12)};
    private readonly StackPanel results=new(){Spacing=8};
    private readonly TextBlock status=new(){TextWrapping=TextWrapping.Wrap};
    private readonly ComboBox period=new(){Header="范围",MinWidth=140};
    private readonly ComboBox key=new(){Header="Key",MinWidth=144};
    private readonly ComboBox model=new(){Header="模型",MinWidth=144};
    private readonly ComboBox endpoint=new(){Header="接口",MinWidth=144};
    private readonly ComboBox outcome=new(){Header="结果",MinWidth=115};
    private readonly StackPanel policies=new(){Spacing=8};
    private readonly Button prev=new(){Content="上一页"},next=new(){Content="下一页"};
    private int page=1;private bool busy,initializing;
    internal bool IsBusy=>busy;
    internal bool VerifiedFixture=>results.Children.Count==1&&results.Children[0] is Expander e&&e.Header?.ToString()?.Contains("Synthetic")==true;
    internal FrameworkElement View=>root;
    internal NativeProxyAuditPanel(NativeProxyApi api,CancellationToken ct)
    {
        this.api=api;this.ct=ct;foreach(var c in new Control[]{period,key,model,endpoint,outcome,prev,next})NativePanelTheme.Attach(c);
        foreach(var item in new[]{"最近调用","近24小时","近7天","近30天","近90天"})period.Items.Add(item);period.SelectedIndex=0;
        foreach(var item in new[]{"全部接口","/v1/responses","/v1/chat/completions","/api/chat","/api/generate","/v1/models","/api/tags","/api/show"})endpoint.Items.Add(item);endpoint.SelectedIndex=0;
        foreach(var item in new[]{"全部结果","成功","失败","中断"})outcome.Items.Add(item);outcome.SelectedIndex=0;
        var settings=NativePanelTheme.Attach(new Expander{Header="采集与保留设置",Content=policies,HorizontalAlignment=HorizontalAlignment.Stretch,HorizontalContentAlignment=HorizontalAlignment.Stretch});NativePanelTheme.Attach(settings);
        settings.Expanding+=async(_,_)=>await Run(LoadPolicies);
        root.Children.Add(settings);
        var filters=new Grid{ColumnSpacing=8,RowSpacing=8};
        for(int i=0;i<2;i++)filters.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(1,GridUnitType.Star)});
        for(int i=0;i<3;i++)filters.RowDefinitions.Add(new RowDefinition{Height=GridLength.Auto});
        FrameworkElement[] items={period,key,model,endpoint,outcome,Action("刷新",async()=>{snapshot=await api.Read(ct);Inventory(snapshot);await Load();})};
        for(int i=0;i<items.Length;i++){Grid.SetColumn(items[i],i%2);Grid.SetRow(items[i],i/2);filters.Children.Add(items[i]);}
        root.Children.Add(filters);root.Children.Add(status);root.Children.Add(results);
        var paging=new StackPanel{Orientation=Orientation.Horizontal,Spacing=8};paging.Children.Add(prev);paging.Children.Add(next);root.Children.Add(paging);
        prev.Click+=async(_,_)=>await Run(async()=>{if(page>1){page--;await Load();}});
        next.Click+=async(_,_)=>await Run(async()=>{page++;await Load();});
        foreach(var c in new[]{period,key,model,endpoint,outcome})c.SelectionChanged+=async(_,_)=>{if(!initializing){page=1;await Run(Load);}};
    }
    private static string Value(JsonElement x,string p)=>x.ValueKind==JsonValueKind.Object&&x.TryGetProperty(p,out var v)&&v.ValueKind!=JsonValueKind.Null&&v.ValueKind!=JsonValueKind.Undefined?v.ToString():"未记录";
    private static string Label(object? item)=>item is ComboBoxItem c?c.Content?.ToString()??"":item?.ToString()??"";
    private string? Id=>key.SelectedItem is ComboBoxItem c?c.Tag as string:null;
    private string? Model=>model.SelectedIndex>0?Label(model.SelectedItem):null;
    private string? Endpoint=>endpoint.SelectedIndex>0?Label(endpoint.SelectedItem):null;
    private string? Outcome=>outcome.SelectedIndex switch{1=>"ok",2=>"failed",3=>"aborted",_=>null};
    internal void Inventory(NativeProxySnapshot s)
    {
        snapshot=s;initializing=true;
        var old=Id;var oldModel=Model;
        key.Items.Clear();key.Items.Add(new ComboBoxItem{Content="全部 Key"});
        foreach(var item in s.Keys)key.Items.Add(new ComboBoxItem{Content=item.Label,Tag=item.Id});
        key.SelectedIndex=Enumerable.Range(0,key.Items.Count).FirstOrDefault(i=>(key.Items[i] as ComboBoxItem)?.Tag as string==old);
        model.Items.Clear();model.Items.Add("全部模型");foreach(var m in s.Models)model.Items.Add(m);
        model.SelectedIndex=Math.Max(0,model.Items.IndexOf(oldModel??""));
        initializing=false;
    }
    internal void SelectKey(string id){initializing=true;key.SelectedIndex=Enumerable.Range(0,key.Items.Count).FirstOrDefault(i=>(key.Items[i] as ComboBoxItem)?.Tag as string==id);page=1;initializing=false;}
    internal async Task LoadOnOpen()=>await Run(async()=>{if(snapshot==null){snapshot=await api.Read(ct);Inventory(snapshot);}await Load();});
    private Button Action(string label,Func<Task> action)
    {
        var b=new Button{Content=label,MinHeight=38,CornerRadius=new CornerRadius(10)};NativePanelTheme.Attach(b);
        b.Click+=async(_,_)=>{b.IsEnabled=false;try{await Run(action);}finally{b.IsEnabled=true;}};
        return b;
    }
    private async Task Run(Func<Task> action)
    {
        if(busy||ct.IsCancellationRequested)return;busy=true;status.Text="正在读取…";
        try{await action();if(status.Text=="正在读取…")status.Text="";}
        catch(OperationCanceledException){}catch{status.Text="未确认操作结果，请刷新核对。";}
        finally{busy=false;}
    }
    private bool Matches(JsonElement row)
    {
        if(Id!=null&&Value(row,"keyId")!=Id)return false;
        if(Model!=null&&Value(row,"model")!=Model&&Value(row,"requestedModel")!=Model)return false;
        if(Endpoint!=null&&Value(row,"endpoint")!=Endpoint)return false;
        if(Outcome!=null&&Value(row,"outcome")!=Outcome)return false;
        return true;
    }
    private string KeyName(string id)=>snapshot?.Keys.FirstOrDefault(k=>k.Id==id)?.Label??id;
    private static string Result(string x)=>x switch{"ok"=>"成功","failed"=>"失败","aborted"=>"中断",_=>x};
    private static string Time(JsonElement row){if(row.TryGetProperty("at",out var t)&&t.ValueKind==JsonValueKind.Number&&t.TryGetInt64(out var ms))return DateTimeOffset.FromUnixTimeMilliseconds(ms).ToLocalTime().ToString("yyyy-MM-dd HH:mm:ss");return DateTimeOffset.TryParse(Value(row,"at"),out var d)?d.ToLocalTime().ToString("yyyy-MM-dd HH:mm:ss"):Value(row,"at");}
    private async Task Load()
    {
        results.Children.Clear();
        if(snapshot==null)return;
        if(period.SelectedIndex<=0){
            var rows=(snapshot.Recent??Array.Empty<JsonElement>()).Where(Matches).ToArray();
            foreach(var r in rows)results.Children.Add(Card(r,r));
            prev.IsEnabled=next.IsEnabled=false;status.Text=$"{rows.Length} 次调用";return;
        }
        var days=period.SelectedIndex switch{1=>1,2=>7,3=>30,_=>90};
        long to=DateTimeOffset.UtcNow.ToUnixTimeMilliseconds()+1;
        var query=new Dictionary<string,object>{{"from",to-days*86400000L},{"to",to},{"page",page},{"size",25}};
        if(Id!=null)query["keyId"]=Id;if(Model!=null)query["model"]=Model;if(Endpoint!=null)query["endpoint"]=Endpoint;
        var list=await api.AuditList(query,ct);
        if(ct.IsCancellationRequested)return;
        foreach(var r in list.GetProperty("rows").EnumerateArray()){
            JsonElement? call=r.TryGetProperty("call",out var c)&&c.ValueKind==JsonValueKind.Object?c:null;
            if(Outcome!=null&&(call==null||Value(call.Value,"outcome")!=Outcome))continue;
            results.Children.Add(Card(r,call));
        }
        var total=list.GetProperty("total").GetInt32();prev.IsEnabled=page>1;next.IsEnabled=page*25<total;
        status.Text=$"共 {total} 条 · 第 {page} 页";
    }
    private static readonly (string Label,string Key)[] fields={
        ("HTTP 状态","http"),("客户端","client"),("总耗时 ms","ms"),("首批数据 ms","firstByteMs"),("输入正文 B","inBytes"),("输出正文 B","outBytes"),
        ("请求模型","requestedModel"),("提交模型","model"),("代理模式","runtime"),("请求思考强度","requestedEffort"),("配置思考强度","configuredEffort"),("提交思考强度","executionEffort"),
        ("流式","stream"),("输出格式","format"),("工具选择","toolChoice"),("工具数","tools"),("输入项数","items"),("图片数","images"),("并行工具","parallelTools"),
        ("Temperature","temperature"),("Top P","topP"),("最大 Token","maxTokens"),("Seed","seed"),("输入 Token","inputTokens"),("输出 Token","outputTokens"),("缓存输入 Token","cachedTokens"),("推理 Token","reasoningTokens")};
    private FrameworkElement Card(JsonElement r,JsonElement? call)
    {
        var body=new StackPanel{Spacing=8,Padding=new Thickness(7)};
        if(call is JsonElement x){var grid=new Grid{ColumnSpacing=10,RowSpacing=5};for(int i=0;i<2;i++)grid.ColumnDefinitions.Add(new ColumnDefinition());for(int i=0;i<(fields.Length+1)/2;i++)grid.RowDefinitions.Add(new RowDefinition{Height=GridLength.Auto});
            for(int i=0;i<fields.Length;i++){var (name,p)=fields[i];var pair=new StackPanel{Spacing=1};pair.Children.Add(new TextBlock{Text=name,FontSize=11,Opacity=.7});pair.Children.Add(new TextBlock{Text=Value(x,p),TextWrapping=TextWrapping.Wrap,IsTextSelectionEnabled=true});Grid.SetColumn(pair,i%2);Grid.SetRow(pair,i/2);grid.Children.Add(pair);}body.Children.Add(grid);
        }else body.Children.Add(new TextBlock{Text="该历史记录未关联调用明细"});
        body.Children.Add(Action("查看完整请求",()=>Detail(Value(r,"id"))));
        return NativePanelTheme.Attach(new Expander{Header=$"{Time(r)} · {KeyName(Value(r,"keyId"))} · {Value(r,"endpoint")} · {Result(Value(call??r,"outcome"))}",Content=body,HorizontalAlignment=HorizontalAlignment.Stretch,HorizontalContentAlignment=HorizontalAlignment.Stretch});
    }
    internal async Task Detail(string id,StackPanel? fixture=null)
    {
        var item=await api.AuditDetail(id,ct);if(item.ValueKind!=JsonValueKind.Object||!item.TryGetProperty("body",out var body)){status.Text="该次调用未保存正文或无法精确关联。";return;}
        var holder=new StackPanel{Spacing=10};
        holder.Children.Add(new TextBlock{Text=$"{Time(item)} · {Value(item,"keyLabel")} · {Value(item,"endpoint")}",TextWrapping=TextWrapping.Wrap});
        if(Value(item,"captureStatus")!="json")holder.Children.Add(new TextBlock{Text="请求未包含可保存的合法 JSON。"});
        else{
            var raw=new TextBox{Text="",IsReadOnly=true,TextWrapping=TextWrapping.Wrap,AcceptsReturn=true,MaxHeight=480,Visibility=Visibility.Collapsed};NativePanelTheme.Attach(raw);
            var display=new Button{Content="展开完整 JSON 正文"};NativePanelTheme.Attach(display);
            void Expand(){raw.Text=body.GetRawText();raw.Visibility=Visibility.Visible;display.Visibility=Visibility.Collapsed;} display.Click+=(_,_)=>Expand();
            holder.Children.Add(display);holder.Children.Add(raw);
            foreach(var uri in ImageData(body)){var preview=new Image{MaxHeight=350,Stretch=Microsoft.UI.Xaml.Media.Stretch.Uniform};var show=new Button{Content="显示请求图片"};NativePanelTheme.Attach(show);async Task Decode(){try{var comma=uri.IndexOf(',');var bytes=Convert.FromBase64String(uri[(comma+1)..]);using var stream=new InMemoryRandomAccessStream();using var writer=new DataWriter(stream);writer.WriteBytes(bytes);await writer.StoreAsync();await writer.FlushAsync();writer.DetachStream();stream.Seek(0);var bitmap=new BitmapImage{DecodePixelWidth=800};await bitmap.SetSourceAsync(stream);preview.Source=bitmap;show.Visibility=Visibility.Collapsed;}catch{show.Content="图片格式无法预览（正文保留）";}} show.Click+=async(_,_)=>await Decode();if(fixture!=null)await Decode();holder.Children.Add(show);holder.Children.Add(preview);}
            if(fixture!=null){
                Expand();
                if(!raw.Text.Contains("synthetic-body")||holder.Children.OfType<Image>().Single().Source is not BitmapImage img||img.PixelWidth<=0)throw new InvalidOperationException("audit detail fixture");
                fixture.Children.Add(holder);return;
            }
            try{await new ContentDialog{Title="请求正文",Content=new ScrollViewer{Content=holder,MaxHeight=620},CloseButtonText="关闭",XamlRoot=root.XamlRoot}.ShowAsync();}finally{raw.Text="";holder.Children.Clear();}return;
        }
        await new ContentDialog{Title="请求正文",Content=holder,CloseButtonText="关闭",XamlRoot=root.XamlRoot}.ShowAsync();
    }
    private static IEnumerable<string> ImageData(JsonElement root)
    {
        var stack=new Stack<JsonElement>();stack.Push(root);
        while(stack.TryPop(out var x)){
            if(x.ValueKind==JsonValueKind.Object){foreach(var p in x.EnumerateObject())stack.Push(p.Value);}
            else if(x.ValueKind==JsonValueKind.Array){foreach(var p in x.EnumerateArray())stack.Push(p);}
            else if(x.ValueKind==JsonValueKind.String){var value=x.GetString()??"";if(new[]{"data:image/png;base64,","data:image/jpeg;base64,","data:image/webp;base64,","data:image/gif;base64,"}.Any(p=>value.StartsWith(p,StringComparison.OrdinalIgnoreCase)))yield return value;else if(value.StartsWith("iVBORw0KGgo"))yield return "data:image/png;base64,"+value;else if(value.StartsWith("/9j/"))yield return "data:image/jpeg;base64,"+value;}
        }
    }
    private async Task LoadPolicies()
    {
        var data=await api.AuditSettings(ct);policies.Children.Clear();if(data.TryGetProperty("available",out var available)&&available.ValueKind==JsonValueKind.False){policies.Children.Add(new TextBlock{Text="记录服务暂不可用"});return;}
        var defaults=data.GetProperty("default");
        var enabled=new ToggleSwitch{Header="默认采集",IsOn=defaults.GetProperty("enabled").GetBoolean()};NativePanelTheme.Attach(enabled);
        var days=new NumberBox{Header="保留天数",Value=defaults.GetProperty("days").GetInt32(),Minimum=1,Maximum=90};NativePanelTheme.Attach(days);
        policies.Children.Add(enabled);policies.Children.Add(days);policies.Children.Add(Action("保存全局设置",async()=>{await api.SetDefaultAudit(enabled.IsOn,(int)days.Value,ct);await LoadPolicies();}));
        if(snapshot==null)return;
        foreach(var item in data.GetProperty("keys").EnumerateArray()){
            var k=snapshot.Keys.FirstOrDefault(v=>v.Id==Value(item,"id"));if(k==null)continue;
            var ov=item.GetProperty("override");var mode=new ComboBox{Header=k.Label+" 采集",MinWidth=125};NativePanelTheme.Attach(mode);foreach(var v in new[]{"继承全局","开启","关闭"})mode.Items.Add(v);mode.SelectedIndex=ov.GetProperty("enabled").ValueKind switch{JsonValueKind.True=>1,JsonValueKind.False=>2,_=>0};
            var n=new NumberBox{Header="保留天数（空白继承）",Minimum=1,Maximum=90,Value=ov.GetProperty("days").ValueKind==JsonValueKind.Number?ov.GetProperty("days").GetInt32():double.NaN};NativePanelTheme.Attach(n);
            policies.Children.Add(mode);policies.Children.Add(n);policies.Children.Add(Action("保存 "+k.Label,async()=>{await api.SetKeyAudit(k,mode.SelectedIndex==0?null:mode.SelectedIndex==1,double.IsNaN(n.Value)?null:(int)n.Value,ct);await LoadPolicies();}));
        }
    }
}

