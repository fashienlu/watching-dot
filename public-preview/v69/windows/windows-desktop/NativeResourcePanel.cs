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
internal sealed class NativeResourcePanel : IDisposable
{
    private readonly ComboBox metric=new(){Header="指标",ItemsSource=new[]{"CPU","内存","GPU","显存"},SelectedIndex=0};
    private readonly ComboBox period=new(){Header="时间",ItemsSource=new[]{"15 分钟","60 分钟"},SelectedIndex=0};
    private readonly Canvas chart=new(){Height=300};
    private readonly Slider threshold=new(){Minimum=0,Maximum=100,StepFrequency=0.1,Value=3,Width=170};
    private readonly TextBlock thresholdText=new();
    private readonly StackPanel thresholdRow=new(){Orientation=Orientation.Horizontal,Spacing=10};
    private readonly TextBlock hover=new(){TextWrapping=TextWrapping.Wrap};
    private readonly TextBlock info=new(){TextWrapping=TextWrapping.Wrap};
    private readonly TextBlock legend=new(){TextWrapping=TextWrapping.Wrap};
    private readonly Dictionary<string,TextBlock> cards=new(StringComparer.Ordinal);
    private NativeResources.Current? current;
    private NativeResources.History? history;
    private NativeResources.Point[] points=>history?.Points??Array.Empty<NativeResources.Point>();
    private CancellationTokenSource? request;
    private bool busy,disposed,historyVisible;
    private int generation;
    internal StackPanel View {get;}=new(){Spacing=10};
    internal NativeResourcePanel(){
        var tools=new StackPanel{Orientation=Orientation.Horizontal,Spacing=12};
        tools.Children.Add(metric);tools.Children.Add(period);
        View.Children.Add(tools);thresholdRow.Children.Add(new TextBlock{Text="CPU 合并阈值",VerticalAlignment=VerticalAlignment.Center});thresholdRow.Children.Add(threshold);thresholdRow.Children.Add(thresholdText);thresholdText.Text="3.0%";View.Children.Add(thresholdRow);View.Children.Add(info);View.Children.Add(chart);View.Children.Add(hover);View.Children.Add(legend);
        AutomationProperties.SetName(chart,"资源历史曲线");
        metric.SelectionChanged+=(_,_)=>{thresholdRow.Visibility=Metric==0?Visibility.Visible:Visibility.Collapsed;Reset();};
        threshold.ValueChanged+=(_,_)=>{thresholdText.Text=$"{threshold.Value:F1}%";Draw();};
        period.SelectionChanged+=(_,_)=>Reset();
        chart.SizeChanged+=(_,_)=>Draw();
    }
    private int Metric=>Math.Max(0,metric.SelectedIndex);
    internal void HistoryVisible(bool visible){if(historyVisible!=visible){historyVisible=visible;Reset();}}
    private void Reset(){generation++;request?.Cancel();history=null;info.Text="等待下一次采样";UpdateCards();Draw();}
    internal void Suspend(){generation++;request?.Cancel();}
    internal void ClearCards()=>cards.Clear();
    internal int VerifiedPointCount=>points.Length;
    internal string VerifiedCardText(string id)=>cards.TryGetValue(id,out var x)?x.Text:"";
    internal TextBlock Card(string id){
        var text=new TextBlock{Opacity=.8,TextWrapping=TextWrapping.Wrap};
        cards[id]=text;UpdateCard(id,text);return text;
    }
    private void UpdateCards(){foreach(var e in cards)UpdateCard(e.Key,e.Value);}
    private void UpdateCard(string id,TextBlock text){var labels=new[]{"CPU","内存","GPU","显存"};long now=DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();text.Text=string.Join("    ",Enumerable.Range(0,labels.Length).Select(i=>labels[i]+" "+NativeResources.Format(current?.Value(id,i,now),i)));}
    internal async Task TickAsync(BigMessages session,bool windowVisible){
        if(disposed||!windowVisible||busy)return;
        busy=true;
        int g=generation,m=Metric,min=period.SelectedIndex==1?60:15;
        using var stop=new CancellationTokenSource();request=stop;
        try{
            try{current=NativeResources.ParseCurrent(await session.ReadResourceAsync(false,m,min,stop.Token));}
            catch{current=null;}
            if(g!=generation||stop.IsCancellationRequested)return;
            UpdateCards();
            if(!historyVisible)return;
            try{
                var next=NativeResources.ParseHistory(await session.ReadResourceAsync(true,m,min,stop.Token));
                if(g!=generation||stop.IsCancellationRequested)return;
                history=next;
                info.Text=points.Length==0?"未采到历史":$"{DateTimeOffset.FromUnixTimeMilliseconds(points[0].At).ToLocalTime():HH:mm:ss}–{DateTimeOffset.FromUnixTimeMilliseconds(points[^1].At).ToLocalTime():HH:mm:ss}  ·  {points.Length} 个样本  ·  {NativeResources.Unit(m).Trim()}";
            }catch{
                if(g!=generation||stop.IsCancellationRequested)return;
                history=null;info.Text="无法读取资源历史";
            }
            Draw();
        }finally{request=null;busy=false;}
    }
    private void Draw(){
        chart.Children.Clear();
        legend.Text="";
        if(points.Length==0||chart.ActualWidth<80)return;
        var palette=View.ActualTheme==ElementTheme.Dark?new[]{Colors.WhiteSmoke,Colors.MediumAquamarine,Colors.SandyBrown,Colors.Plum,Colors.LightPink,Colors.YellowGreen}:new[]{Colors.DimGray,Colors.Teal,Colors.SaddleBrown,Colors.DarkMagenta,Colors.Crimson,Colors.OliveDrab};
        var keys=points.SelectMany(p=>p.Values.Keys).Distinct(StringComparer.Ordinal).ToArray();
        var other=Metric==0?keys.Where(k=>k!="system:main"&&points.Where(p=>p.Values.ContainsKey(k)).Max(p=>p.Values[k])<threshold.Value).ToArray():Array.Empty<string>();
        var shown=keys.Where(k=>!other.Contains(k)).Concat(other.Length>0?new[]{"__other__"}:Array.Empty<string>()).ToArray();
        double? Read(NativeResources.Point p,string k){ if(k!="__other__")return p.Values.TryGetValue(k,out var v)?v:null;var n=other.Where(p.Values.ContainsKey).Select(id=>p.Values[id]).ToArray();return n.Length==0?null:n.Sum(); }
        var series=shown.Select((id,i)=>(Label:id=="__other__"?"其他":history!.Labels[id],Color:palette[i%palette.Length],Values:points.Select(p=>Read(p,id)).ToArray())).ToArray();
        hover.Text=other.Length>0?"合并项目："+string.Join("、",other.Select(k=>history!.Labels[k])):"";
        var max=series.SelectMany(s=>s.Values).Where(x=>x.HasValue).Select(x=>x!.Value).DefaultIfEmpty(1).Max();
        max=Math.Max(1,max);
        var span=Math.Max(1,points[^1].At-points[0].At);
        legend.Text=string.Join("     ",series.Where(s=>s.Values.Any(x=>x.HasValue)).Select(s=>s.Label+" "+NativeResources.Format(s.Values[^1],Metric)));
        if(legend.Text.Length==0)legend.Text="未采到历史";
        foreach(var s in series){
            Polyline? segment=null;
            for(int i=0;i<points.Length;i++){
                if(i>0&&points[i].At-points[i-1].At>25000)segment=null;
                if(s.Values[i] is not double v){segment=null;continue;}
                var x=2+(chart.ActualWidth-4)*(points[i].At-points[0].At)/span;
                var y=2+(chart.Height-4)*(1-v/max);
                if(segment==null){segment=new Polyline{Stroke=new SolidColorBrush(s.Color),StrokeThickness=2};chart.Children.Add(segment);}
                segment.Points.Add(new Point(x,y));
            }
        }
    }
    public void Dispose(){disposed=true;generation++;request?.Cancel();cards.Clear();}
}

