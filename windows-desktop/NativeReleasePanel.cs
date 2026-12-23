using System;
using System.Globalization;
using System.Reflection;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
namespace WatchingDot;
internal sealed class NativeReleasePanel {
    private readonly Func<BigMessages?> reader;
    private readonly StackPanel content=new(){Spacing=12};
    private readonly Expander root=new(){Header="版本与更新日志",HorizontalAlignment=HorizontalAlignment.Stretch,HorizontalContentAlignment=HorizontalAlignment.Stretch};
    private bool busy;
    internal FrameworkElement View=>root;
    internal NativeReleasePanel(Func<BigMessages?> reader){this.reader=reader;root.Content=content;root.Expanding+=async(_,_)=>await Load();}
    private async Task Load(){if(busy)return;busy=true;content.Children.Clear();content.Children.Add(new TextBlock{Text="读取实际发布版本…"});
        try{
            using var budget=new CancellationTokenSource(TimeSpan.FromSeconds(8));
            var r=await (reader()??throw new InvalidOperationException()).ReadReleaseAsync(budget.Token);
            var version=r.GetProperty("version").GetString();if(version==null||!Regex.IsMatch(version,@"\Av[0-9]+(?:\.[0-9]+){1,3}\z"))throw new FormatException();
            var published=r.TryGetProperty("publishedAt",out var t)&&t.ValueKind==JsonValueKind.String&&DateTimeOffset.TryParseExact(t.GetString(),"yyyy-MM-dd'T'HH:mm:sszzz",CultureInfo.InvariantCulture,DateTimeStyles.None,out var date)?date.ToOffset(TimeSpan.FromHours(8)).ToString("yyyy-MM-dd HH:mm:ss")+"（北京时间）":"未取得发布时间";
            content.Children.Clear();content.Children.Add(new TextBlock{Text=version+" · "+published,FontWeight=Microsoft.UI.Text.FontWeights.SemiBold,TextWrapping=TextWrapping.Wrap});
            using var stream=Assembly.GetExecutingAssembly().GetManifestResourceStream("wd-release-notes.json")??throw new InvalidOperationException();using var notes=JsonDocument.Parse(stream);
            var source = r.TryGetProperty("notes",out var serverNotes)&&serverNotes.ValueKind==JsonValueKind.Array&&serverNotes.GetArrayLength()<=100 ? serverNotes : notes.RootElement;
            foreach(var line in source.EnumerateArray()){
                var title=line.GetProperty("title").GetString()??"";var rowVersion=line.GetProperty("version").GetString();if(!Version.TryParse(rowVersion?.Contains('.')==true?rowVersion.TrimStart('v'):rowVersion?.TrimStart('v')+".0",out var rv)||!Version.TryParse(version.TrimStart('v'),out var current)||rv.CompareTo(current)>0)continue;
                var items=new StackPanel{Spacing=4};items.Children.Add(new TextBlock{Text=title,FontWeight=Microsoft.UI.Text.FontWeights.SemiBold,TextWrapping=TextWrapping.Wrap});
                items.Children.Add(new TextBlock{Text=rowVersion==version?published:line.GetProperty("date").GetString(),Opacity=.75,TextWrapping=TextWrapping.Wrap});
                foreach(var entry in line.GetProperty("items").EnumerateArray())items.Children.Add(new TextBlock{Text="• "+entry.GetString(),TextWrapping=TextWrapping.Wrap});content.Children.Add(items);
            }
        }catch{content.Children.Clear();content.Children.Add(new TextBlock{Text="暂未取得服务器版本，请稍后重新展开。",TextWrapping=TextWrapping.Wrap});}
        finally{busy=false;}
    }
}
