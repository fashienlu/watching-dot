using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
namespace WatchingDot;

internal sealed class NativeProxyMeterPanel:StackPanel
{
    private readonly NativeProxyApi api;
    private readonly CancellationToken lifetime;
    private readonly ComboBox preset=new(){Header="时间范围（北京时间）",ItemsSource=new[]{"近5小时","近24小时","近7天","自定义"},SelectedIndex=1};
    private readonly ComboBox interval=new(){Header="统计间隔",ItemsSource=new[]{"自动","5分钟","15分钟","1小时","1天"},SelectedIndex=0};
    private readonly ComboBox metric=new(){Header="Token 指标",ItemsSource=new[]{"全部","输入","缓存输入","输出","推理输出"},SelectedIndex=0};
    private readonly ComboBox group=new(){Header="分组",ItemsSource=new[]{"总计","Key","模型"},SelectedIndex=0};
    private readonly DatePicker beginDate=new(){Header="开始日期"},endDate=new(){Header="结束日期"};
    private readonly TimePicker beginTime=new(){Header="开始时间",ClockIdentifier="24HourClock"},endTime=new(){Header="结束时间",ClockIdentifier="24HourClock"};
    private readonly StackPanel dates=new(){Spacing=4},keyChoices=new(){Spacing=4},modelChoices=new(){Spacing=4},accounts=new(){Spacing=4};
    private readonly TextBlock status=new(){TextWrapping=TextWrapping.Wrap},summary=new(){TextWrapping=TextWrapping.Wrap};
    private readonly ToggleSwitch tips=new(){Header="额度提示（固定开启）",IsEnabled=false};
    private readonly NativeTrend quota=new("5小时／周额度余量随时间",true),tokens=new("Token 用量随时间",false);
    private readonly Dictionary<string,string> labels=new(StringComparer.Ordinal);
    private readonly HashSet<string> keyIds=new(StringComparer.Ordinal),models=new(StringComparer.Ordinal);
    private readonly HashSet<string> selectedKeys=new(StringComparer.Ordinal),selectedModels=new(StringComparer.Ordinal);
    private NativeProxyMeter? report;
    private bool busy;internal bool IsBusy=>busy;
    private readonly Button refresh=new(){Content="刷新额度与统计"};
    internal NativeProxyMeterPanel(NativeProxyApi api,CancellationToken lifetime){
        this.api=api;this.lifetime=lifetime;Spacing=8;
        var now=DateTimeOffset.UtcNow.ToOffset(TimeSpan.FromHours(8));beginDate.Date=now.AddDays(-1);beginTime.Time=now.TimeOfDay;endDate.Date=now;endTime.Time=now.TimeOfDay;
        dates.Children.Add(beginDate);dates.Children.Add(beginTime);dates.Children.Add(endDate);dates.Children.Add(endTime);dates.Visibility=Visibility.Collapsed;
        Children.Add(new TextBlock{Text="代理用量统计",FontSize=18});Children.Add(preset);Children.Add(dates);Children.Add(interval);
        var filters=new StackPanel{Spacing=8};
        filters.Children.Add(new Expander{Header="按 Key 筛选（可多选；不选为全部）",Content=new ScrollViewer{Content=keyChoices,MaxHeight=200},HorizontalAlignment=HorizontalAlignment.Stretch,HorizontalContentAlignment=HorizontalAlignment.Stretch});
        filters.Children.Add(new Expander{Header="按模型筛选（可多选；不选为全部）",Content=new ScrollViewer{Content=modelChoices,MaxHeight=200},HorizontalAlignment=HorizontalAlignment.Stretch,HorizontalContentAlignment=HorizontalAlignment.Stretch});
        var clear=new Button{Content="清除筛选"};clear.Click+=(_,_)=>{if(busy)return;selectedKeys.Clear();selectedModels.Clear();RenderChoices();};filters.Children.Add(clear);
        Children.Add(filters);Children.Add(refresh);Children.Add(status);Children.Add(summary);
        NativeMeterStyle.Neutral(tips);Children.Add(tips);Children.Add(quota.View);Children.Add(accounts);Children.Add(metric);Children.Add(group);Children.Add(tokens.View);
        preset.SelectionChanged+=(_,_)=>dates.Visibility=preset.SelectedIndex==3?Visibility.Visible:Visibility.Collapsed;
        metric.SelectionChanged+=(_,_)=>Draw();group.SelectionChanged+=(_,_)=>Draw();
        refresh.Click+=async(_,_)=>await Refresh(true);
        var timer=new DispatcherTimer{Interval=TimeSpan.FromSeconds(30)};
        timer.Tick+=async(_,_)=>{if(IsLoaded&&!lifetime.IsCancellationRequested)await Refresh();};
        Loaded+=(_,_)=>timer.Start();Unloaded+=(_,_)=>timer.Stop();
        status.Text="刷新后按时间、Key、模型查看正式服务统计。";
    }
    internal void Inventory(NativeProxySnapshot snapshot){
        labels.Clear();keyIds.Clear();foreach(var k in snapshot.Keys){labels[k.Id]=k.Label;keyIds.Add(k.Id);}
        foreach(var m in snapshot.Models)models.Add(m);
        selectedKeys.IntersectWith(keyIds);RenderChoices();
    }
    private void RenderChoices(){
        keyChoices.Children.Clear();modelChoices.Children.Clear();
        void Fill(StackPanel target,IEnumerable<string> options,HashSet<string> chosen,Func<string,string> label){
            foreach(var id in options.OrderBy(label,StringComparer.CurrentCulture)){
                var cb=new CheckBox{Content=new TextBlock{Text=label(id),TextWrapping=TextWrapping.Wrap},IsChecked=chosen.Contains(id)};NativeMeterStyle.Neutral(cb);
                cb.Checked+=(_,_)=>chosen.Add(id);cb.Unchecked+=(_,_)=>chosen.Remove(id);target.Children.Add(cb);
            }
        }
        Fill(keyChoices,keyIds,selectedKeys,id=>labels.TryGetValue(id,out var n)?n:"已移除 Key");
        Fill(modelChoices,models,selectedModels,id=>id=="__unknown__"?"未知模型":id);
    }
    private ProxyMeterQuery Query(){
        long to=DateTimeOffset.UtcNow.ToUnixTimeMilliseconds(),from=to-(preset.SelectedIndex==0?5:preset.SelectedIndex==2?168:24)*3600000L;
        if(preset.SelectedIndex==3){
            long Read(DatePicker d,TimePicker t)=>new DateTimeOffset(d.Date.Date+t.Time,TimeSpan.FromHours(8)).ToUnixTimeMilliseconds();
            from=Read(beginDate,beginTime);to=Read(endDate,endTime);
        }
        return new(from,to,selectedKeys.ToArray(),selectedModels.ToArray(),new[]{"auto","5m","15m","1h","1d"}[Math.Max(0,interval.SelectedIndex)]);
    }
    internal async Task Refresh(bool force=false){
        if(busy||lifetime.IsCancellationRequested)return;busy=true;refresh.IsEnabled=false;tips.IsEnabled=false;status.Text="正在读取正式统计…";
        try{
            var requested=Query();_ = requested.Json();
            if(keyIds.Count==0){Inventory(await api.Read(lifetime));requested=Query();}
            var next=await api.Meter(requested with{Force=force},lifetime);if(lifetime.IsCancellationRequested)return;
            for(int i=0;next.Pending&&i<10;i++){await Task.Delay(1200,lifetime);next=await api.Meter(requested,lifetime);}if(lifetime.IsCancellationRequested)return;
            report=next;foreach(var model in next.ObservedModels)models.Add(model);RenderChoices();
            var s=next.Totals;summary.Text=$"请求 {s.Requests:N0} · 失败 {s.Failed:N0}\n输入 {s.Input:N0} · 输出 {s.Output:N0} · 用量未知请求 {s.UnknownRequests:N0}";
            tips.IsOn=s.Tips;
            accounts.Children.Clear();int index=0;foreach(var a in next.Accounts){
                string Relative(long reset){var h=Math.Max(0,(reset-DateTimeOffset.UtcNow.ToUnixTimeSeconds())/3600.0);if(h<1)return "不足1小时后刷新";var n=(long)Math.Round(h,MidpointRounding.AwayFromZero);return $"约{n/24}天{n%24}小时后刷新";}
                string Format(double? rem,long? reset,bool week=false)=>rem.HasValue?$"{rem.Value:0.#}% · {(reset.HasValue?(week?Relative(reset.Value):Beijing(reset.Value*1000)+" 刷新"):"刷新时间未知")}":"未获取";
                accounts.Children.Add(new TextBlock{Text=(next.Accounts.Length>1?$"额度来源 {++index} · ":"")+$"更新时间 {Beijing(a.At)}\n5小时 {Format(a.Five,a.FiveReset)}\n周额度 {Format(a.Week,a.WeekReset,true)}",TextWrapping=TextWrapping.Wrap});
            }
            status.Text=next.Pending?"额度仍在更新":$"已读取 · {Beijing(DateTimeOffset.UtcNow.ToUnixTimeMilliseconds())}";Draw();
        }catch(ArgumentException){status.Text="请选择有效时间与筛选范围；最多 366 天、2500 个时间桶。";}
        catch(OperationCanceledException){}
        catch{status.Text="统计读取失败；保留上次真实结果，可缩短时间范围后重试。";}
        finally{busy=false;refresh.IsEnabled=true;}
    }
    internal bool VerifiedFixture=>report!=null&&quota.VerifiedPlot&&tokens.VerifiedPlot&&summary.Text.Contains("3")&&accounts.Children.Count==1;
    internal FrameworkElement FixtureChart=>quota.View;
    internal static string Beijing(long ms)=>DateTimeOffset.FromUnixTimeMilliseconds(ms).ToOffset(TimeSpan.FromHours(8)).ToString("MM/dd HH:mm");
    private void Draw(){if(report==null)return;quota.Set(report.Quota);tokens.Set(report.TokenLines(Math.Max(0,metric.SelectedIndex),Math.Max(0,group.SelectedIndex),labels));}
}
internal sealed class NativeTrend
{
    private readonly Canvas plot=new(){Height=242};private readonly StackPanel legend=new(){Spacing=2};
    private readonly TextBlock title=new(){FontSize=16,TextWrapping=TextWrapping.Wrap},axis=new(){TextWrapping=TextWrapping.Wrap},detail=new(){TextWrapping=TextWrapping.Wrap};
    internal StackPanel View{get;}=new(){Spacing=6};
    private readonly bool quota;
    private long lastHover; private ProxyMeterLine[] lines=Array.Empty<ProxyMeterLine>();private readonly HashSet<string> hidden=new(StringComparer.Ordinal);
    private (long lo,long hi,double max) scale;
    internal NativeTrend(string name,bool quota){
        this.quota=quota;title.Text=name;View.Children.Add(title);View.Children.Add(axis);View.Children.Add(plot);View.Children.Add(new ScrollViewer{Content=detail,MaxHeight=100});View.Children.Add(new ScrollViewer{Content=legend,MaxHeight=150});
        AutomationProperties.SetName(plot,name);plot.SizeChanged+=(_,_)=>Draw();plot.PointerMoved+=(_,e)=>Hover(e.GetCurrentPoint(plot).Position.X);
        plot.PointerExited+=(_,_)=>detail.Text="";
        View.ActualThemeChanged+=(_,_)=>{var colors=Palette;for(int i=0;i<legend.Children.Count;i++)if(legend.Children[i] is CheckBox cb&&cb.Content is TextBlock t)t.Foreground=new SolidColorBrush(colors[i%colors.Length]);Draw();};
    }
    private Windows.UI.Color[] Palette=>View.ActualTheme==ElementTheme.Dark?new[]{Colors.WhiteSmoke,Colors.MediumAquamarine,Colors.SandyBrown,Colors.Plum,Colors.LightPink,Colors.YellowGreen}:new[]{Colors.DimGray,Colors.Teal,Colors.SaddleBrown,Colors.DarkMagenta,Colors.Crimson,Colors.OliveDrab};
    internal void Set(ProxyMeterLine[] value){
        lines=value;hidden.IntersectWith(lines.Select(l=>l.Id));legend.Children.Clear();var palette=Palette;
        for(int i=0;i<lines.Length;i++){
            var l=lines[i];var text=new TextBlock{Text=l.Title,Foreground=new SolidColorBrush(palette[i%palette.Length]),TextWrapping=TextWrapping.Wrap};
            var cb=new CheckBox{Content=text,IsChecked=!hidden.Contains(l.Id)};NativeMeterStyle.Neutral(cb);
            cb.Checked+=(_,_)=>{hidden.Remove(l.Id);Draw();};cb.Unchecked+=(_,_)=>{hidden.Add(l.Id);Draw();};legend.Children.Add(cb);
        }Draw();
    }
    private void Draw(){
        plot.Children.Clear();scale=default;var points=lines.SelectMany(x=>x.Points).ToArray();
        if(points.Length==0){axis.Text="当前范围没有可验证记录";return;}
        if(plot.ActualWidth<75)return;
        var visible=lines.Where(l=>!hidden.Contains(l.Id)).ToArray();
        if(visible.Length>24){axis.Text="可见曲线过多，请在图例中取消部分或缩小筛选范围。";return;}
        var valid=visible.SelectMany(l=>l.Points).Where(p=>p.Value.HasValue).ToArray();
        if(valid.Length==0){axis.Text="所有曲线已隐藏";return;}
        long lo=points.Min(p=>p.At),hi=points.Max(p=>p.At);double max=quota?100:Math.Max(1,valid.Max(p=>p.Value!.Value));scale=(lo,hi,max);
        var palette=Palette;const double margin=55;double width=plot.ActualWidth-margin-5,height=plot.Height-14;
        double X(long at)=>margin+(hi==lo?width/2:width*(at-lo)/(hi-lo));
        double Y(double n)=>6+height*(1-n/max);
        axis.Text=$"{NativeProxyMeterPanel.Beijing(lo)} – {NativeProxyMeterPanel.Beijing(hi)}   0～{max:N0}{(quota?"%":" Token")}";
        for(int i=0;i<=4;i++){var grid=new Line{X1=margin,X2=width+margin,Y1=6+height*i/4,Y2=6+height*i/4,Stroke=new SolidColorBrush(Colors.Gray),Opacity=.25,StrokeThickness=1};plot.Children.Add(grid);var tick=new TextBlock{Text=(max*(4-i)/4).ToString("0.##")+(quota?"%":""),FontSize=11,Width=margin-6,TextTrimming=TextTrimming.CharacterEllipsis,Foreground=new SolidColorBrush(View.ActualTheme==ElementTheme.Dark?Colors.LightGray:Colors.DimGray)};Canvas.SetTop(tick,Math.Clamp(6+height*i/4-7,0,plot.Height-16));Canvas.SetLeft(tick,0);plot.Children.Add(tick);}
        for(int i=0;i<lines.Length;i++){
            var l=lines[i];if(hidden.Contains(l.Id))continue;var brush=new SolidColorBrush(palette[i%palette.Length]);Polyline? line=null;
            foreach(var p in l.Points){
                if(!p.Value.HasValue){line=null;continue;}
                var x=X(p.At);var y=Y(p.Value.Value);
                if(line==null){line=new Polyline{Stroke=brush,StrokeThickness=2,Opacity=l.Estimated?.65:1};if(l.Week)line.StrokeDashArray=new DoubleCollection{4,3};plot.Children.Add(line);}
                line.Points.Add(new Point(x,y));
                if((quota&&l.Points.Length<=64)||l.Points.Length==1){var point=new Ellipse{Width=5,Height=5,Fill=brush};Canvas.SetLeft(point,x-2.5);Canvas.SetTop(point,y-2.5);plot.Children.Add(point);}
            }
        }
    }
    private static ProxyMeterPoint? Nearest(ProxyMeterPoint[] points,long at){
        int lo=0,hi=points.Length;while(lo<hi){int mid=(lo+hi)/2;if(points[mid].At<at)lo=mid+1;else hi=mid;}
        int left=lo-1,right=lo;while(left>=0||right<points.Length){bool takeLeft=right>=points.Length||(left>=0&&at-points[left].At<=points[right].At-at);var p=takeLeft?points[left--]:points[right++];if(p.Value.HasValue)return p;}return null;
    }
    internal bool VerifiedPlot=>plot.ActualWidth>=75&&plot.Children.OfType<Polyline>().Any();
    private void Hover(double x){
        if(scale.max<=0||plot.ActualWidth<75)return;long now=Environment.TickCount64;if(now-lastHover<100)return;lastHover=now;
        long at=scale.lo+(long)(Math.Clamp((x-55)/(plot.ActualWidth-60),0,1)*(scale.hi-scale.lo));
        var entries=lines.Where(l=>!hidden.Contains(l.Id)).Take(24).Select(l=>{
            var selected=Nearest(l.Points,at);
            return selected==null?null:$"{l.Title} · {selected.Value:0.#}{(quota?"%":" Token")} · {NativeProxyMeterPanel.Beijing(selected.At)}"+(selected.Reset.HasValue?$"（{NativeProxyMeterPanel.Beijing(selected.Reset.Value*1000)} 刷新）":"");
        }).Where(s=>s!=null);
        detail.Text=string.Join("\n",entries);
    }
}

internal static class NativeMeterStyle
{
    internal static void Neutral(Control control){
        void Add(string theme,Windows.UI.Color fill,Windows.UI.Color hover,Windows.UI.Color pressed,Windows.UI.Color glyph){
            var d=new ResourceDictionary();
            foreach(var state in new[]{"Checked","Indeterminate"}){
                foreach(var change in new[]{("",fill),("PointerOver",hover),("Pressed",pressed)}){
                    d["CheckBoxCheckBackgroundFill"+state+change.Item1]=new SolidColorBrush(change.Item2);
                    d["CheckBoxCheckBackgroundStroke"+state+change.Item1]=new SolidColorBrush(change.Item2);
                    d["CheckBoxCheckGlyphForeground"+state+change.Item1]=new SolidColorBrush(glyph);
                }
            }
            foreach(var change in new[]{("",fill),("PointerOver",hover),("Pressed",pressed)}){d["ToggleSwitchFillOn"+change.Item1]=new SolidColorBrush(change.Item2);d["ToggleSwitchStrokeOn"+change.Item1]=new SolidColorBrush(change.Item2);}
            control.Resources.ThemeDictionaries[theme]=d;
        }
        Add("Light",Colors.DimGray,Colors.Gray,Colors.DarkGray,Colors.White);
        Add("Dark",Colors.Gainsboro,Colors.LightGray,Colors.Silver,Colors.Black);
    }
}
