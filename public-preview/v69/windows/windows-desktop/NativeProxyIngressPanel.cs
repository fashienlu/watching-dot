using System;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using System.Collections.Generic;
using Windows.ApplicationModel.DataTransfer;

namespace WatchingDot;
internal sealed class NativeProxyIngressPanel:StackPanel{
    private readonly Action<string>? fixtureClipboard;
    private string? selection;
    private readonly List<Control> themed=new();
    private readonly TextBlock message=new(){TextWrapping=TextWrapping.Wrap};
    internal NativeProxyIngressPanel(Action<string>? fixtureClipboard=null){this.fixtureClipboard=fixtureClipboard;Spacing=8;ActualThemeChanged+=(_,_)=>Paint();Show(null,Array.Empty<string>());}
    private SolidColorBrush Brush(byte level)=>new(Windows.UI.Color.FromArgb(255,level,level,level));
    private void Paint(){
        bool dark=ActualTheme==ElementTheme.Dark;
        Background=Brush(dark?(byte)16:(byte)255);
        foreach(var child in Children)if(child is StackPanel group)group.Background=Brush(dark?(byte)25:(byte)247);
        var text=Brush(dark?(byte)245:(byte)20);
        var control=Brush(dark?(byte)37:(byte)255);
        var border=Brush(dark?(byte)119:(byte)155);
        foreach(var item in themed){item.Foreground=text;item.Background=control;item.BorderBrush=border;}
    }
    private T RegisterControl<T>(T control) where T:Control{themed.Add(control);return control;}
    private static TextBlock Text(string text)=>new(){Text=text,TextWrapping=TextWrapping.Wrap};
    private void Copy(string value){
        try{if(fixtureClipboard!=null)fixtureClipboard(value);else{var p=new DataPackage();p.SetText(value);Clipboard.SetContent(p);}message.Text="已复制地址或模型 ID。";}
        catch{message.Text="复制失败，请选择文本手动复制。";}
    }
    private void AddCopy(StackPanel into,string label,string value){
        into.Children.Add(Text(label));
        var field=RegisterControl(new TextBox{Text=value,IsReadOnly=true,TextWrapping=TextWrapping.Wrap,AcceptsReturn=true,HorizontalAlignment=HorizontalAlignment.Stretch});
        var b=RegisterControl(new Button{Content="复制"});b.Click+=(_,_)=>Copy(value);into.Children.Add(field);into.Children.Add(b);
    }
    internal void Show(NativePublicIngress? receipt,IEnumerable<string> advertised,string? serviceDefault=null){
        Children.Clear();themed.Clear();message.Text="";
        Children.Add(new TextBlock{Text="API 入口与模型",FontSize=18});Children.Add(message);
        if(receipt==null)Children.Add(Text("公网入口状态未确认；保留已配置的私网入口。"));
        foreach(var ingress in NativeProxyIngresses.List(receipt)){
            var group=new StackPanel(){Spacing=8,Padding=new Thickness(14),CornerRadius=new CornerRadius(14)};
            group.Children.Add(Text(ingress.Label));group.Children.Add(Text(ingress.Hint));
            AddCopy(group,"OpenAI 客户端 Base URL",ingress.OpenAiBase);
            if(ingress.Ollama) AddCopy(group,"Ollama Base URL",ingress.Base);
            if(ingress.Base.StartsWith("https://"))group.Children.Add(new HyperlinkButton{Content="健康检查页",NavigateUri=new Uri(ingress.Base)});
            var details=new StackPanel(){Spacing=5};
            details.Children.Add(Text(ingress.Protocols));
            foreach(var route in ingress.Routes()) AddCopy(details,ingress.RouteLabel(route.Url)+" · "+route.Method,route.Url);
            details.Visibility=Visibility.Collapsed;var toggle=RegisterControl(new Button{Content="API 类型及接口地址",HorizontalAlignment=HorizontalAlignment.Stretch});toggle.Click+=(_,_)=>details.Visibility=details.Visibility==Visibility.Visible?Visibility.Collapsed:Visibility.Visible;group.Children.Add(toggle);group.Children.Add(details);
            Children.Add(group);
        }
        var models=NativeProxyIngresses.Models(advertised);
        Children.Add(Text("服务默认模型 · "+(serviceDefault??"未确认")));
        if(models.Length==0){Children.Add(Text("尚未确认模型列表。"));Paint();return;}
        var select=RegisterControl(new ComboBox{Header="当前选中 · 仅用于复制",ItemsSource=models,SelectedIndex=Math.Max(0,Array.IndexOf(models,selection)),HorizontalAlignment=HorizontalAlignment.Stretch});
        select.SelectionChanged+=(_,_)=>selection=select.SelectedItem as string;
        var copy=RegisterControl(new Button{Content="复制模型 ID"});copy.Click+=(_,_)=>{if(select.SelectedItem is string model)Copy(model);};
        Children.Add(select);Children.Add(copy);Paint();
    }
}



