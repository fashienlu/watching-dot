using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using Windows.Graphics;
using Windows.Graphics.Imaging;
using Windows.Storage;
using Forms = System.Windows.Forms;

namespace WatchingDot;

public sealed partial class MainWindow : Window
{
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(IntPtr hwnd);

    private readonly DesktopSession session;
    private readonly Forms.NotifyIcon icon;
    private readonly DispatcherTimer poll = new() { Interval = TimeSpan.FromSeconds(5) };
    private NativeDevicePanel? toolsPanel; private readonly NativeResourcePanel resources=new(); private NativeProxyPanel? proxyPanel; private NativeDavPanel? davPanel; private NativeMediaPanel? cameraMedia,desktopMedia;
    private void StopMedia(){cameraMedia?.Close();desktopMedia?.Close();}
    private readonly DispatcherTimer resourcePoll=new(){Interval=TimeSpan.FromSeconds(10)};
    private readonly DispatcherTimer notice = new() { Interval = TimeSpan.FromSeconds(3) };
    private readonly bool capture = Environment.GetCommandLineArgs().Any(a=>a is "--verify-desktop" or "--verify-proxy-ingress-offscreen");
    private readonly bool offscreenIngressQa = Environment.GetCommandLineArgs().Contains("--verify-proxy-ingress-offscreen");
    private bool exiting, busy, updatingSwitch, loaded, narrow;
    private string? lastRows;
    private Reply? current;
    private Snapshot? renderedSnapshot;

    internal MainWindow(DesktopSession ownedSession)
    {
        session=ownedSession;
        StartupTrace.Mark("window-constructor");
        InitializeComponent(); Settings.Children.Insert(0,new NativeReleasePanel(()=>session.ResourceReader).View);ResourceArea.Children.Add(resources.View);resourcePoll.Tick+=async (_,_)=>await RefreshResourcesAsync();Rows.SizeChanged+=(_,_)=>ReflowServiceCards();
        ConfigureTitleBar();
        SetupHistory();
        InitializeTheme();
        var path = Path.Combine(AppContext.BaseDirectory, "watching-dot.ico");
        AppWindow.SetIcon(path);
        var scale = GetDpiForWindow(WinRT.Interop.WindowNative.GetWindowHandle(this)) / 96.0;
        var area = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Primary).WorkArea;
        int width = (int)(1060 * scale), height = (int)(800 * scale);
        if (!capture)
        {
            width = Math.Min(width, (int)(area.Width * 0.92));
            height = Math.Min(height, (int)(area.Height * 0.92));
        }
        AppWindow.MoveAndResize(new RectInt32(capture ? -30000 : area.X + (area.Width - width) / 2, area.Y + (area.Height - height) / 2, width, height));
        Forms.WindowsFormsSynchronizationContext.AutoInstall = false;
        var menu = new Forms.ContextMenuStrip();
        menu.Items.Add("打开 Watching Dot Public Preview", null, (_, _) => DispatcherQueue.TryEnqueue(Restore));
        menu.Items.Add("退出", null, (_, _) => DispatcherQueue.TryEnqueue(async () => await QuitAsync()));
        icon = new Forms.NotifyIcon
        {
            Icon = new System.Drawing.Icon(path, 32, 32), Text = "Watching Dot Public Preview",
            Visible = !offscreenIngressQa, ContextMenuStrip = menu
        };
        icon.DoubleClick += (_, _) => DispatcherQueue.TryEnqueue(Restore);
        AppWindow.Closing += OnClosing;
        AppWindow.Changed += (window, _) => {
            if (!exiting && window.IsVisible && window.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized })
                DispatcherQueue.TryEnqueue(() => { if (!exiting && window.IsVisible && window.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized }) {StopMedia();toolsPanel?.Close();window.Hide();} });
        };
        notice.Tick += (_, _) => { notice.Stop(); Toast.IsOpen = false; };
        poll.Tick += async (_, _) => { if (!busy && !exiting) { if(AppWindow.IsVisible)await ReadAsync(); if(session.Direct)await SyncBanner(null); if(AppWindow.IsVisible||ReceivePopups.IsOn)await RefreshHistoryAsync(); } };
    }

    [System.Runtime.InteropServices.DllImport("user32.dll",EntryPoint="GetWindowLongPtrW",SetLastError=true)]
    private static extern nint QaGetWindowLongPtr(nint hwnd,int index);
    [System.Runtime.InteropServices.DllImport("user32.dll",EntryPoint="SetWindowLongPtrW",SetLastError=true)]
    private static extern nint QaSetWindowLongPtr(nint hwnd,int index,nint value);
    internal void ShowOffscreenIngressQa(){
        if(!offscreenIngressQa||AppWindow.Position.X>-10000)throw new InvalidOperationException("QA window is not safely offscreen");
        var hwnd=WinRT.Interop.WindowNative.GetWindowHandle(this);
        const long noActivate=0x08000000L,toolWindow=0x80L;
        var style=QaGetWindowLongPtr(hwnd,-20).ToInt64();
        QaSetWindowLongPtr(hwnd,-20,new IntPtr(style|noActivate|toolWindow));
        if((QaGetWindowLongPtr(hwnd,-20).ToInt64()&noActivate)==0)throw new InvalidOperationException("QA no-activation style unavailable");
        AppWindow.Show(false);
        if(AppWindow.Position.X>-10000){AppWindow.Hide();throw new InvalidOperationException("QA window moved to visible screen");}
    }
    private async void OnLoaded(object sender, RoutedEventArgs e)
    {
        StartupTrace.Mark("window-loaded");
        if (loaded) return;
        loaded = true;
        await Task.Yield();
        Navigate(false);
        await ReadAsync();
        if (exiting) return;
        if (capture)
        {
            try { await VerifyAsync(); }
            catch (Exception error) { File.WriteAllText(Path.Combine(AppContext.BaseDirectory,"capture-failure.txt"),error.GetType().Name + ": " + error.Message + error.StackTrace); Environment.ExitCode = 2; }
            finally { await QuitAsync(); }
        }
        else {poll.Start();resourcePoll.Start();await RefreshResourcesAsync();if(!session.Direct)ConnectMessages(this,new RoutedEventArgs());}
    }

    private void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (exiting) return;
        args.Cancel = true;
        resources.Suspend();StopMedia();toolsPanel?.Close();sender.Hide();
    }

    private void Restore()
    {
        if (exiting) return;

        if (AppWindow.Presenter is OverlappedPresenter p && p.State == OverlappedPresenterState.Minimized) p.Restore();
        AppWindow.Show();
        Activate();
    }

    private async Task QuitAsync()
    {
        if (exiting) return;
        exiting = true;
        poll.Stop();resourcePoll.Stop();resources.Dispose();StopMedia();toolsPanel?.Close();
        notice.Stop();
        Surface.IsHitTestVisible = false;
        try {
            if(toolsPanel!=null)await toolsPanel.Shutdown;
            await session.DisposeAsync();
        }
        finally
        {
            icon.Visible = false;
            icon.ContextMenuStrip?.Dispose();
            icon.Icon?.Dispose();
            icon.Dispose();
            Close();
        }
    }

    private async void ConfirmExit(object sender, RoutedEventArgs e)
    {
        if (await ConfirmAsync("退出 Watching Dot Public Preview？", "仅结束桌面宿主。Big 服务和浏览器继续运行。", "退出"))
            await QuitAsync();
    }

    private void OnSizeChanged(object sender, SizeChangedEventArgs e)
    {
        bool compact = e.NewSize.Width < 850;
        if (compact == narrow) return;
        narrow = compact;
        Layout.DisplayMode = compact ? SplitViewDisplayMode.Overlay : SplitViewDisplayMode.Inline;
        Layout.IsPaneOpen = !compact;
    }

    private void TogglePane(object sender, RoutedEventArgs e) => Layout.IsPaneOpen = !Layout.IsPaneOpen;
    private void ShowServices(object sender, RoutedEventArgs e) { Navigate(false); OpenService(null); }
    private void ShowSettings(object sender, RoutedEventArgs e) => Navigate(true);
    private void ShowTools(object sender,RoutedEventArgs e){
        Navigate(false);StopMedia();Overview.Visibility=Visibility.Collapsed;Settings.Visibility=Visibility.Collapsed;ToolArea.Visibility=Visibility.Visible;
        resources.HistoryVisible(false);resources.Suspend();PageTitle.Text="工具";DetailBack.Visibility=Visibility.Collapsed;SelectNav(ToolsNav);PaintServiceNavigation();
        if(toolsPanel==null){toolsPanel=new NativeDevicePanel(()=>session.ToolsReader,()=>WinRT.Interop.WindowNative.GetWindowHandle(this),session);ToolArea.Children.Add(toolsPanel.View);}toolsPanel.Activate();
    }
    private async void OnRefresh(object sender, RoutedEventArgs e) => await ReadAsync();

    private Button? selectedNav;
    private bool themeReady;
    private static string ThemePath => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"WatchingDotPublic","desktop-theme.txt");
    private SolidColorBrush Gray(byte value) => new(Windows.UI.Color.FromArgb(255,value,value,value));
    private void InitializeTheme()
    {
        int preference = 0;
        if (!capture) try { if(File.Exists(ThemePath)) int.TryParse(File.ReadAllText(ThemePath),out preference); } catch { }
        ThemeChoice.SelectedIndex = capture ? 2 : Math.Clamp(preference,0,2);
        themeReady = true;
        Surface.ActualThemeChanged += (_,_) => PaintTheme();
        ApplyTheme();
    }
    private void OnThemeChanged(object sender, SelectionChangedEventArgs e)
    {
        if(!themeReady) return;
        ApplyTheme();
        if(!capture) try {
            Directory.CreateDirectory(Path.GetDirectoryName(ThemePath)!);
            File.WriteAllText(ThemePath,ThemeChoice.SelectedIndex.ToString());
        } catch { }
    }
    private void ApplyTheme()
    {
        Surface.RequestedTheme = ThemeChoice.SelectedIndex switch {1=>ElementTheme.Light,2=>ElementTheme.Dark,_=>ElementTheme.Default};
        PaintTheme();
    }
    private void ConfigureTitleBar()
    {
        ExtendsContentIntoTitleBar=true;
        SetTitleBar(AppTitleBar);
        AppWindow.TitleBar.PreferredHeightOption=TitleBarHeightOption.Tall;
        AppTitleBar.Loaded+=(_,_)=>UpdateTitleBarInsets();
        AppTitleBar.SizeChanged+=(_,_)=>UpdateTitleBarInsets();
        UpdateTitleBarInsets();
    }
    private void UpdateTitleBarInsets()
    {
        var scale=Surface.XamlRoot?.RasterizationScale??Math.Max(1.0,GetDpiForWindow(WinRT.Interop.WindowNative.GetWindowHandle(this))/96.0);
        var left=AppWindow.TitleBar.LeftInset/scale; if(Math.Abs(TitleLeftInset.Width.Value-left)>0.5)TitleLeftInset.Width=new GridLength(left);
        var right=AppWindow.TitleBar.RightInset/scale; if(Math.Abs(TitleRightInset.Width.Value-right)>0.5)TitleRightInset.Width=new GridLength(right);
    }
    private void PaintTitleBar(bool dark)
    {
        var t=AppWindow.TitleBar;
        var canvas=dark?Microsoft.UI.Colors.Black:Windows.UI.Color.FromArgb(255,250,250,250);
        var ink=dark?Microsoft.UI.Colors.White:Windows.UI.Color.FromArgb(255,28,28,28);
        var inactive=dark?Windows.UI.Color.FromArgb(255,160,160,160):Windows.UI.Color.FromArgb(255,100,100,100);
        t.BackgroundColor=canvas;t.InactiveBackgroundColor=canvas;t.ForegroundColor=ink;t.InactiveForegroundColor=inactive;
        t.ButtonBackgroundColor=Microsoft.UI.Colors.Transparent;t.ButtonInactiveBackgroundColor=Microsoft.UI.Colors.Transparent;
        t.ButtonForegroundColor=ink;t.ButtonInactiveForegroundColor=inactive;
        t.ButtonHoverBackgroundColor=Windows.UI.Color.FromArgb(255,dark?(byte)42:(byte)229,dark?(byte)42:(byte)229,dark?(byte)42:(byte)229);
        t.ButtonPressedBackgroundColor=Windows.UI.Color.FromArgb(255,dark?(byte)66:(byte)209,dark?(byte)66:(byte)209,dark?(byte)66:(byte)209);
        t.ButtonHoverForegroundColor=ink;t.ButtonPressedForegroundColor=ink;
        AppTitleText.Foreground=new SolidColorBrush(ink);
    }
    private bool TitleBarMatches(bool dark)
    {
        var t=AppWindow.TitleBar;
        return ExtendsContentIntoTitleBar&&AppTitleBar.ActualHeight>=32&&TitleRightInset.Width.Value>=0&&t.ButtonBackgroundColor==Microsoft.UI.Colors.Transparent&&t.ButtonForegroundColor==(dark?Microsoft.UI.Colors.White:Windows.UI.Color.FromArgb(255,28,28,28))&&t.BackgroundColor==(dark?Microsoft.UI.Colors.Black:Windows.UI.Color.FromArgb(255,250,250,250));
    }
    private void PaintTheme()
    {
        var dark=Surface.ActualTheme==ElementTheme.Dark;
        Surface.Background=Gray(dark?(byte)0:(byte)250);
        NavigationSurface.Background=Gray(dark?(byte)17:(byte)248);
        OverviewSurface.Background=Gray(dark?(byte)17:(byte)248);
        // Opaque dark surface, no tint from Mica/system accent.
        if(dark && SystemBackdrop is not null)SystemBackdrop=null;
        PaintTitleBar(dark);
        if(selectedNav is not null) SelectNav(selectedNav);PaintServiceNavigation();
    }
    private void SelectNav(Button active)
    {
        var animate=selectedNav is not null && new Windows.UI.ViewManagement.UISettings().AnimationsEnabled;
        NavPill.TranslationTransition=animate ? new Microsoft.UI.Xaml.Vector3Transition { Duration=TimeSpan.FromMilliseconds(150) } : null;
        var offset=NavItems.Children.IndexOf(active)*(active.Height+NavItems.Spacing);
        NavPill.Translation=new System.Numerics.Vector3(0,(float)offset,0);
        selectedNav=active;
        var dark=Surface.ActualTheme==ElementTheme.Dark;
        foreach(var button in new[]{ServicesNav,ToolsNav,SettingsNav}){
            button.Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetItemStatus(button,button==active ? "已选中" : "");
            if(button==active) button.Foreground=Gray(255);
            else button.ClearValue(Control.ForegroundProperty);
        }
    }

    private void Navigate(bool settings)
    {
        Refresh.Visibility=Visibility.Visible;
        toolsPanel?.Close();ToolArea.Visibility=Visibility.Collapsed;
        if(settings)StopMedia();
        if (narrow) Layout.IsPaneOpen = false;
        History.Visibility = Visibility.Collapsed;
        Body.Visibility = Visibility.Visible;
        PageTitle.Text = settings ? "设置" : "服务中心";
        Settings.Visibility = settings ? Visibility.Visible : Visibility.Collapsed;
        Overview.Visibility = settings ? Visibility.Collapsed : Visibility.Visible;resources.HistoryVisible(!settings);
        SelectNav(settings ? SettingsNav : ServicesNav);
        SyncDetailChrome();
        Body.ChangeView(null, 0, null, true);
        if (new Windows.UI.ViewManagement.UISettings().AnimationsEnabled)
        {
            var visual = Microsoft.UI.Xaml.Hosting.ElementCompositionPreview.GetElementVisual(PageTitle);
            var fade = visual.Compositor.CreateScalarKeyFrameAnimation();
            fade.InsertKeyFrame(0, 0.45f);
            fade.InsertKeyFrame(1, 1f);
            fade.Duration = TimeSpan.FromMilliseconds(145);
            visual.StartAnimation("Opacity", fade);
        }
    }

    private async Task RefreshResourcesAsync(){ if(exiting||capture)return;var visible=AppWindow.IsVisible&&Body.Visibility==Visibility.Visible&&Overview.Visibility==Visibility.Visible;if(!visible){resources.Suspend();return;}if(session.ResourceReader is BigMessages reader)await resources.TickAsync(reader,true); }
    private Task ReadAsync() => RequestAsync(new { op = "status" });

    private async Task RequestAsync(object command, string? success = null)
    {
        if (busy || exiting) return;
        busy = true;
        Refresh.IsEnabled = WebSwitch.IsEnabled = false;
        try
        {
            var response = await session.SendAsync(command);
            if (exiting) return;
            if (!response.Ok || response.Snapshot == null) { Fail(response.Error ?? "后台未确认，请刷新后重试。"); return; }
            current = response;
            SetWeb(response.Web, response.Url);
            Render(response.Snapshot);
            if (success != null || !Problem.IsOpen || Problem.Title == "后台连接中断") Problem.IsOpen = false;
            if (success != null) Notify(success);
        }
        catch (Exception)
        {
            if (!exiting) Fail("请确认 backend 目录包含配套的桌面宿主。操作没有自动重发。", true);
        }
        finally
        {
            busy = false;
            Refresh.IsEnabled = true;
            WebSwitch.IsEnabled = current != null;
        }
    }

    private void Fail(string reason, bool offline = false)
    {
        if (offline)
        {
            current = null;
            Rows.IsHitTestVisible = false;
            Updated.Text = "状态已过期";
        }
        SetWeb(current?.Web == true, current?.Url);
        Problem.Title = offline ? "后台连接中断" : "操作未完成";
        Problem.Message = reason;
        Problem.IsOpen = true;
    }

    private static bool ValidPublicOwnedWeb(Uri uri,bool fixture){
        if(uri.Scheme!="https"||uri.UserInfo.Length!=0||uri.AbsolutePath!="/wd"||uri.Query.Length!=0||uri.Fragment.Length!=0||uri.Port!=(fixture?29446:28446))return false;
        if(!System.Net.IPAddress.TryParse(uri.Host,out var ip)||ip.AddressFamily!=System.Net.Sockets.AddressFamily.InterNetwork||ip.ToString()!=uri.Host)return false;
        var b=ip.GetAddressBytes();return uri.Host=="127.0.0.1"||b[0]==10||b[0]==100&&b[1]>=64&&b[1]<=127||b[0]==172&&b[1]>=16&&b[1]<=31||b[0]==192&&b[1]==168;
    }

    private void SetWeb(bool enabled, string? url)
    {
        updatingSwitch = true;
        try { WebSwitch.IsOn = enabled; }
        finally { updatingSwitch = false; }
        Endpoint.Visibility = enabled ? Visibility.Visible : Visibility.Collapsed;
        var address = enabled && Uri.TryCreate(url, UriKind.Absolute, out var uri) && ValidPublicOwnedWeb(uri,capture) ? uri : null;
        Address.NavigateUri = address;
        Address.Content = address?.AbsoluteUri ?? "Big 入口不可用";
    }

    private async void OnWebChanged(object sender, RoutedEventArgs e)
    {
        if (updatingSwitch || !loaded || busy || current == null) return;
        var enabled = WebSwitch.IsOn;
        await RequestAsync(new { op = "web", enabled }, enabled ? "Web 控制台已开启" : "Web 控制台已关闭");
    }

    private string? servicePage;
    private readonly List<string> navOrder=new();
    private readonly HashSet<string> navPins=new();
    private bool navLoaded,userServiceOrder;
    private static string NavPath=>Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"WatchingDotPublic","service-order-v1.json");
    private static string[][]? ReadNavPreferences(string path){
        if(!File.Exists(path)||new FileInfo(path).Length>16384)return null;
        var values=System.Text.Json.JsonSerializer.Deserialize<string[][]>(File.ReadAllText(path));
        if(values is not {Length:2}||values.Any(v=>v==null||v.Any(string.IsNullOrWhiteSpace)))return null;
        return values.Select(v=>v.Distinct(StringComparer.Ordinal).ToArray()).ToArray();
    }
    private static void WriteNavPreferences(string path,IEnumerable<string> order,IEnumerable<string> pins){
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        var tmp=path+"."+Guid.NewGuid().ToString("N");
        try{File.WriteAllText(tmp,System.Text.Json.JsonSerializer.Serialize(new[]{order.ToArray(),pins.ToArray()}));File.Move(tmp,path,true);}
        finally{if(File.Exists(tmp))File.Delete(tmp);}
    }
    private void LoadNav(){
        if(navLoaded||capture)return;
        navLoaded=true;
        try{
            var values=ReadNavPreferences(NavPath);if(values==null)return;
            navOrder.AddRange(values[0]);navPins.UnionWith(values[1]);userServiceOrder=navOrder.Count>0||navPins.Count>0;
        }catch(Exception){Updated.Text="无法读取服务排序";}
    }
    private void ArrangeService(string id,int step){
        var snap=capture?renderedSnapshot:current?.Snapshot;
        if(snap==null)return;
        var index=navOrder.IndexOf(id);
        if(index<0)return;
        if(step==0){if(!navPins.Remove(id))navPins.Add(id);}
        else{
            int next=index+step;
            if(next<0||next>=navOrder.Count||navPins.Contains(id)!=navPins.Contains(navOrder[next]))return;
            (navOrder[index],navOrder[next])=(navOrder[next],navOrder[index]);
        }
        userServiceOrder=true;lastRows="";Render(snap);
        if(capture)return;
        try{WriteNavPreferences(NavPath,navOrder,navPins);}catch(Exception){Updated.Text="服务排序仅本次生效";}
    }
    private void OpenService(string? id){
        var snap=capture?renderedSnapshot:current?.Snapshot??renderedSnapshot;
        if(snap==null||proxyPanel?.IsBusy==true||davPanel?.IsBusy==true)return;
        if(id!=null&&!ServiceCatalog.Cards(snap.Services).Any(c=>c.Service.Id==id))return;
        if(servicePage!=id)StopMedia();
        servicePage=id;lastRows="";Render(snap);Body.ChangeView(null,0,null,new Windows.UI.ViewManagement.UISettings().AnimationsEnabled==false);
        if(!capture&&current?.Snapshot==null){Rows.IsHitTestVisible=false;Updated.Text="状态已过期";}
    }
    private void BackService(object sender,RoutedEventArgs e){
        if(History.Visibility==Visibility.Visible){Navigate(false);OpenService("receiver");}
        else OpenService(null);
    }
    private string DisplayService(string id,string fallback)=>id=="receiver"?"消息":fallback;
    private void SyncDetailChrome(){
        bool visible=Overview.Visibility==Visibility.Visible&&Body.Visibility==Visibility.Visible;
        bool detail=servicePage!=null;
        var home=detail?Visibility.Collapsed:Visibility.Visible;
        OverviewHeader.Visibility=home;OverviewSurface.Visibility=home;ServiceSectionTitle.Visibility=home;ResourceHeading.Visibility=home;ResourceArea.Visibility=home;
        resources.HistoryVisible(visible&&!detail);
        bool history=History.Visibility==Visibility.Visible;
        DetailBack.Visibility=visible&&detail||history?Visibility.Visible:Visibility.Collapsed;
        if(visible){
            var card=renderedSnapshot==null?null:ServiceCatalog.Cards(renderedSnapshot.Services).FirstOrDefault(c=>c.Service.Id==servicePage);
            PageTitle.Text=card==null?"服务中心":DisplayService(card.Service.Id,card.Service.Name);
        }
        PaintServiceNavigation();
    }
    private void PaintServiceNavigation(){
        if(ServiceNavItems==null)return;
        bool visible=Overview.Visibility==Visibility.Visible&&Body.Visibility==Visibility.Visible||History.Visibility==Visibility.Visible;
        foreach(var b in ServiceNavItems.Children.OfType<Button>()){
            bool active=visible&&string.Equals(b.Tag as string,servicePage,StringComparison.Ordinal);
            b.Background=active?NavPill.Background:new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            if(active)b.Foreground=Gray(255);else b.ClearValue(Control.ForegroundProperty);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetItemStatus(b,active?"已选中":"");
        }
    }
    private void BuildServiceNavigation(ServiceCard[] cards){
        ServiceNavItems.Children.Clear();
        foreach(var card in cards.OrderBy(c=>navOrder.IndexOf(c.Service.Id))){
            var service=card.Service;string id=service.Id,name=DisplayService(id,service.Name);
            var button=new Button{Tag=id,Content=name,Style=(Style)Surface.Resources["Nav"],MinHeight=42,Height=42};
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button,name+"详情");
            ToolTipService.SetToolTip(button,navPins.Contains(id)?"已置顶 · "+name:name);
            button.Click+=(_,_)=>{
                if(proxyPanel?.IsBusy==true||davPanel?.IsBusy==true)return;
                Navigate(false);OpenService(id);
            };ServiceNavItems.Children.Add(button);
        }
        PaintServiceNavigation();
    }
    private static bool Running(Service s) => ServiceCatalog.Running(s);
    private static bool Idle(Service s) => ServiceCatalog.Idle(s);
    private StackPanel ServiceActions(Snapshot state, Service service)
    {
        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        foreach (var (operation,label) in new[]{("start","启动"),("stop","关闭"),("restart","重启")})
        {
            bool enabled=ServiceCatalog.Allowed(state,service,operation,DateTimeOffset.UtcNow.ToUnixTimeMilliseconds());
            var button=new Button {Content=label, IsEnabled=enabled, HorizontalAlignment=HorizontalAlignment.Left, MinHeight=44, MinWidth=62, CornerRadius=new CornerRadius(10)};
            ToolTipService.SetToolTip(button,enabled?label+service.Name:"当前状态或权限不支持此操作");
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button,label+service.Name);
            button.Click+=async (_,_)=>await ActAsync(service,operation,label);
            actions.Children.Add(NativePanelTheme.Attach(button));
        }
        actions.SizeChanged+=(_,e)=>actions.Orientation=e.NewSize.Width<218?Orientation.Vertical:Orientation.Horizontal;
        return actions;
    }
    private static Grid ServiceHeading(Service service,bool sub=false)
    {
        var grid=new Grid {ColumnSpacing=12};
        grid.ColumnDefinitions.Add(new ColumnDefinition());grid.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
        grid.Children.Add(new TextBlock{Text=service.Name,FontSize=sub?15:18,FontWeight=Microsoft.UI.Text.FontWeights.SemiBold,TextWrapping=TextWrapping.Wrap});
        var badge=new TextBlock{Text=ServiceCatalog.State(service),VerticalAlignment=VerticalAlignment.Center,Opacity=0.88};
        Grid.SetColumn(badge,1);grid.Children.Add(badge);return grid;
    }
    private Border Layer(Border b,byte level){
        void Paint(){bool dark=b.ActualTheme==ElementTheme.Dark;b.Background=Gray(dark?level:(byte)248);b.BorderBrush=Gray(dark?(byte)60:(byte)190);}
        b.ActualThemeChanged+=(_,_)=>Paint();b.Loaded+=(_,_)=>Paint();Paint();return b;
    }
    private void Render(Snapshot state)
    {
        Updated.Text="已更新 "+DateTimeOffset.FromUnixTimeMilliseconds(state.At).ToLocalTime().ToString("HH:mm:ss");
        var cards=ServiceCatalog.Cards(state.Services);
        Healthy.Text=cards.Count(c=>Running(c.Service)).ToString();
        Stopped.Text=cards.Count(c=>Idle(c.Service)).ToString();
        Errors.Text=cards.Count(c=>!Running(c.Service)&&!Idle(c.Service)).ToString();
        Rows.IsHitTestVisible=true;
        renderedSnapshot=state;
        var fingerprint=System.Text.Json.JsonSerializer.Serialize(new{state.Controls,cards});
        if(lastRows==fingerprint||proxyPanel?.IsBusy==true||davPanel?.IsBusy==true )return;lastRows=fingerprint;proxyPanel?.Retire();proxyPanel=null;davPanel=null;resources.ClearCards();Rows.Children.Clear();lastCardCount=-1;
        LoadNav();
        var ids=cards.Select(c=>c.Service.Id).ToArray();
        var ordered=(userServiceOrder?navOrder.Where(ids.Contains).Concat(ids):ids).Distinct().OrderByDescending(navPins.Contains).ToArray();
        navOrder.Clear();navOrder.AddRange(ordered);
        if(servicePage!=null&&!ids.Contains(servicePage))servicePage=null;
        BuildServiceNavigation(cards);SyncDetailChrome();
        foreach(var card in cards.OrderBy(c=>navOrder.IndexOf(c.Service.Id)))
        {
            var service=card.Service;
            if(servicePage!=null&&servicePage!=service.Id)continue;
            if(service.Id=="receiver")service=service with {Name="消息"};
            var stack=new StackPanel{Spacing=12,Padding=new Thickness(16)};
            stack.Children.Add(ServiceHeading(service));
            stack.Children.Add(ServiceActions(state,service));
            var content=new StackPanel{Spacing=10};
            if(!string.IsNullOrWhiteSpace(service.Detail)) content.Children.Add(new TextBlock{Text=service.Detail,TextWrapping=TextWrapping.Wrap,Opacity=0.83});
            foreach(var nested in card.Mounts.Concat(card.Relay is null?Array.Empty<Service>():new[]{card.Relay}).Concat(card.Children))
            {
                var part=new StackPanel{Spacing=7,Padding=new Thickness(10)};
                part.Children.Add(ServiceHeading(nested,true));
                if(!string.IsNullOrWhiteSpace(nested.Detail))part.Children.Add(new TextBlock{Text=nested.Detail,TextWrapping=TextWrapping.Wrap,Opacity=0.83});
                part.Children.Add(ServiceActions(state,nested));
                content.Children.Add(Layer(new Border{BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(10),Child=part},26));
            }
                        content.Children.Add(resources.Card(service.Id));
            if(service.Id=="receiver")content.Children.Add(ReceiverControls());
            if(service.Id is "obs-camera" or "obs-desktop"){var media=service.Id=="obs-camera"?(cameraMedia??=new NativeMediaPanel(()=>session.MediaReader,true)):(desktopMedia??=new NativeMediaPanel(()=>session.MediaReader,false));content.Children.Add(media.LaunchButton(()=>Surface.XamlRoot));}
            if(service.Id=="webdav") { davPanel=new NativeDavPanel(()=>session.DavReader,()=>WinRT.Interop.WindowNative.GetWindowHandle(this));content.Children.Add(davPanel.View); }
            if(service.Id=="codex-proxy"&&session.ProxyReader is BigMessages reader){proxyPanel=new NativeProxyPanel(reader);content.Children.Add(proxyPanel);}
            var buttons=new StackPanel{Orientation=Orientation.Horizontal,Spacing=6};
            void Add(string title,Action action,bool enabled=true){
                var b=new Button{Content=title,MinHeight=40,IsEnabled=enabled};
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b,service.Name+" "+title);
                b.Click+=(_,_)=>action();buttons.Children.Add(b);
            }
            if(servicePage==null){
                Add("详情",()=>OpenService(service.Id));
                Add(navPins.Contains(service.Id)?"取消置顶":"置顶",()=>ArrangeService(service.Id,0));
                int i=navOrder.IndexOf(service.Id);
                bool Can(int j)=>j>=0&&j<navOrder.Count&&navPins.Contains(navOrder[j])==navPins.Contains(service.Id);
                Add("↑",()=>ArrangeService(service.Id,-1),Can(i-1));
                Add("↓",()=>ArrangeService(service.Id,1),Can(i+1));
            }else{
                if(service.Id=="receiver"){
                    var chat=new Button{Content="打开消息与历史通知",MinHeight=44};
                    chat.Click+=ShowHistory;content.Children.Insert(0,chat);
                }
                if(!capture&&service.Id=="codex-proxy"&&proxyPanel is NativeProxyPanel openedProxy)
                    openedProxy.Loaded+=async (_,_)=>await openedProxy.LoadOnExpand();
            }
            stack.Children.Add(buttons);
            content.Tag="service-content";content.Visibility=servicePage==null?Visibility.Collapsed:Visibility.Visible;
            stack.Children.Add(content);
            var border=new Border{Tag=service.Id,VerticalAlignment=VerticalAlignment.Top,BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(16),BorderBrush=new SolidColorBrush(Windows.UI.Color.FromArgb(64,127,140,155)),Child=stack};
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(border,service.Name+"服务卡片");Rows.Children.Add(Layer(border,17));
        }
        ReflowServiceCards();
    }

    private int lastColumns,lastCardCount;
    private string lastCardLayout="";
    private void ReflowServiceCards(){
        int columns=Rows.ActualWidth>=980?2:1;
        string layout=servicePage??"";
        if(lastColumns==columns&&lastCardCount==Rows.Children.Count&&lastCardLayout==layout)return;
        lastColumns=columns;lastCardCount=Rows.Children.Count;lastCardLayout=layout;
        Rows.RowDefinitions.Clear();Rows.ColumnDefinitions.Clear();
        for(int i=0;i<columns;i++)Rows.ColumnDefinitions.Add(new ColumnDefinition());
        int row=0,col=0;
        foreach(var child in Rows.Children){
            if(child is not FrameworkElement card)continue;
            bool wide=columns>1&&card.Tag is string id&&servicePage==id;
            if(wide&&col>0){row++;col=0;}
            while(Rows.RowDefinitions.Count<=row)Rows.RowDefinitions.Add(new RowDefinition{Height=GridLength.Auto});
            Grid.SetRow(card,row);Grid.SetColumn(card,col);Grid.SetColumnSpan(card,wide?columns:1);
            if(wide||++col==columns){row++;col=0;}
        }
    }

    private async Task ActAsync(Service service, string operation, string label)
    {
        if (busy || exiting || current == null) return;
        if (capture || !await ConfirmAsync($"{label}{service.Name}？", "将操作 Big 上的实际服务，当前连接可能中断。", label)) return;
        if (current?.Snapshot is not Snapshot fresh || !ServiceCatalog.Allowed(fresh, service, operation, DateTimeOffset.UtcNow.ToUnixTimeMilliseconds())) { Fail("权限已变化，请刷新。"); return; }
        await RequestAsync(new { op = "action", id = service.Id, action = operation }, "后台已接收" + label + "请求");
    }

    private async Task<bool> ConfirmAsync(string title, string body, string label)
    {
        var dialog = new ContentDialog { XamlRoot = Surface.XamlRoot, Title = title, Content = body,
            CloseButtonText = "取消", PrimaryButtonText = label, DefaultButton = ContentDialogButton.Close };
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }

    private void Notify(string text)
    {
        Toast.Title = text;
        Toast.IsOpen = true;
        notice.Stop();
        notice.Start();
    }

    [System.Runtime.InteropServices.DllImport("user32.dll", EntryPoint="PostMessageW")]
    private static extern bool PostMessage(IntPtr hwnd, uint msg, nuint wParam, nint lParam);

    private async Task WaitFixtureToggle(bool expected) { for(int i=0;i<100;i++){if(!busy&&current?.Web==expected&&WebSwitch.IsOn==expected)return;await Task.Delay(100);}throw new InvalidOperationException("toggle timeout"); }
    private async Task VerifyFixtureRoute(int expected) { using var h=BigMessages.LocalTls(new Uri("https://127.0.0.1:29446/"),new System.Net.CookieContainer(),true);using var c=new System.Net.Http.HttpClient(h){Timeout=TimeSpan.FromSeconds(5)};using var r=await c.GetAsync("https://127.0.0.1:29446/wd");if((int)r.StatusCode!=expected)throw new InvalidOperationException("unexpected fixture web status "+(int)r.StatusCode);if(r.Headers.Location!=null)throw new InvalidOperationException("unexpected public preview redirect"); }
    private async Task VerifyAsync()
    {
        for(int i=0;i<5 && (current?.Snapshot==null||current.Snapshot.Services.Length==0);i++){await Task.Delay(500);await ReadAsync();}
        var state = current?.Snapshot ?? throw new InvalidDataException("fixture initialization failed: "+Problem.Message);
        int pid = session.ProcessId;
        if (state.Services.Length == 0 || pid == 0) throw new InvalidDataException();
        Navigate(true);
        int backendPid=current?.BackendPid??0;
        bool managedFixture=backendPid>0 && current?.Url=="https://127.0.0.1:29446/wd";
        if(managedFixture) {
            if (Address.NavigateUri?.AbsoluteUri!="https://127.0.0.1:29446/wd" || !WebSwitch.IsOn) throw new InvalidOperationException("initial managed web");
            await VerifyFixtureRoute(403);
            WebSwitch.IsOn=false;
            await WaitFixtureToggle(false);
            await VerifyFixtureRoute(403);
            if (Address.NavigateUri!=null || current?.BackendPid!=backendPid) throw new InvalidOperationException("off owned state");
            WebSwitch.IsOn=true;
            await WaitFixtureToggle(true);
            await VerifyFixtureRoute(403);
            WebSwitch.IsOn=false;
            await WaitFixtureToggle(false);
            await VerifyFixtureRoute(403);
        } else {
            await RequestAsync(new { op="web", enabled=true });
            if (Address.NavigateUri?.AbsoluteUri != "https://127.0.0.1:28446/wd") throw new InvalidDataException();
            await RequestAsync(new { op="web", enabled=false });
            if (current?.Web != false || Address.NavigateUri != null) throw new InvalidDataException();
        }
        async Task Save(string name, FrameworkElement? element = null)
        {
            await Task.Delay(600);
            var bitmap = new RenderTargetBitmap();
            var target=element??Surface; await bitmap.RenderAsync(target, (int)(target.ActualWidth * 1.25), (int)(target.ActualHeight * 1.25));
            using var stream = new Windows.Storage.Streams.InMemoryRandomAccessStream();
            var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream);
            var pixels = await bitmap.GetPixelsAsync();
            byte[] bytes = new byte[pixels.Length];
            using (var reader = Windows.Storage.Streams.DataReader.FromBuffer(pixels)) reader.ReadBytes(bytes);
            encoder.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied, (uint)bitmap.PixelWidth,
                 (uint)bitmap.PixelHeight, 96, 96, bytes);
            await encoder.FlushAsync();
            stream.Seek(0);
            using var png = stream.AsStreamForRead();
            using var output = File.Create(Path.Combine(AppContext.BaseDirectory,name));
            await png.CopyToAsync(output);
        }
        // Render the same synthetic status shape the canonical Web catalog uses, not production data.
        var sampleRows=new[]{new Service("webdav-c","WebDAV C 盘","healthy", "",null),new Service("webdav-d","WebDAV D 盘","healthy","",null),new Service("receiver","Big 与 Flip 2 互通","healthy","",null),new Service("relay","摄像头推流","healthy","",null,"obs-camera"),new Service("obs-camera","监控","healthy","",null,null,"zte-native"),new Service("obs-desktop","录屏","healthy","",null),new Service("obs-notifier","OBSNotifier","healthy","",null,"obs-desktop"),new Service("codex-proxy","Codex Proxy","healthy","",null),new Service("ssh","SSH","healthy","",null),new Service("tailscale","Tailscale","healthy","",null),new Service("easytier","EasyTier","healthy","",null),new Service("piulink","PiuLink","healthy","",null),new Service("webdav","WebDAV","healthy","",null)};
        var sample=new Snapshot(DateTimeOffset.UtcNow.ToUnixTimeMilliseconds(),sampleRows,new[]{"webdav-c","webdav-d","receiver","obs-camera","obs-desktop","obs-notifier","codex-proxy","webdav"});
        navOrder.Clear();navPins.Clear();userServiceOrder=false;servicePage=null;lastRows="";Navigate(false);Render(sample);
        var names=Rows.Children.OfType<Border>().Select(b=>Microsoft.UI.Xaml.Automation.AutomationProperties.GetName(b)).ToArray();
        if(!names.SequenceEqual(new[]{"WebDAV服务卡片","消息服务卡片","监控服务卡片","录屏服务卡片","Codex Proxy服务卡片"})||Healthy.Text!="5")throw new InvalidOperationException("catalog rendering mismatch: "+string.Join("|",names)+" / "+Healthy.Text);
        var actualChildren=Rows.Children.OfType<Border>().Select(b=>((b.Child as StackPanel)?.Children.OfType<StackPanel>().Single(x=>x.Tag as string=="service-content") as StackPanel)?.Children.OfType<Border>().Count()??-1).ToArray();
        if(!actualChildren.SequenceEqual(new[]{2,0,1,1,0}))throw new InvalidOperationException("nested service rendering mismatch");
        if(Rows.Children.OfType<Border>().Any(b=>!((StackPanel)b.Child).Children.OfType<StackPanel>().Any(x=>x.Tag as string=="service-content"&&x.Visibility==Visibility.Collapsed)))throw new InvalidOperationException("detail visible on home");
        if(managedFixture){
            var reader=session.ResourceReader??throw new InvalidOperationException("resource reader absent");
            var release=await reader.ReadReleaseAsync(System.Threading.CancellationToken.None);if(release.GetProperty("version").GetString()!="v33.24"||release.GetProperty("notes")[0].GetProperty("version").GetString()!="v33.24")throw new InvalidOperationException("canonical release history mismatch");
            await resources.TickAsync(reader,true);
            if(resources.VerifiedPointCount<1||!resources.VerifiedCardText("webdav").Contains("CPU 3.0%")||!resources.VerifiedCardText("codex-proxy").Contains("CPU 0.0%")||!resources.VerifiedCardText("obs-camera").Contains("CPU 0.4%"))throw new InvalidOperationException("resource endpoint or card values mismatch");
        }
        await Task.Delay(300);ReflowServiceCards();
        if(Rows.ActualWidth>=980&&Rows.ColumnDefinitions.Count<2)throw new InvalidOperationException("responsive card layout mismatch");
        await Save("desktop-services-parity.png");
        if(offscreenIngressQa){
            foreach(var width in new[]{320,640,980,1440}){
                Rows.Width=width;await Task.Delay(250);ReflowServiceCards();Rows.UpdateLayout();
                var cards=Rows.Children.OfType<Border>().ToArray();
                if(Math.Abs(Rows.ActualWidth-width)>1||Rows.ColumnDefinitions.Count!=(width>=980?2:1)||cards.Length!=5||
                   cards.Any(b=>b.ActualWidth<=0||b.ActualWidth>width+1||b.Background is not SolidColorBrush fill||fill.Color!=Gray(17).Color))
                    throw new InvalidOperationException("service grid width "+width+" measured "+Rows.ActualWidth);
                await Save("desktop-cards-"+width+".png",Rows);
            }
            Rows.ClearValue(FrameworkElement.WidthProperty);await Task.Delay(200);
        }
        // Native card route and reorder are tested against synthetic services only.
        var originalOrder=navOrder.ToArray();
        OpenService("webdav");await Task.Delay(160);
        if(Rows.Children.Count!=1||Rows.Children[0] is not Border chosen||chosen.Tag as string!="webdav"||ResourceArea.Visibility!=Visibility.Collapsed||OverviewSurface.Visibility!=Visibility.Collapsed||PageTitle.Text!="WebDAV"||DetailBack.Visibility!=Visibility.Visible)throw new InvalidOperationException("service route did not open independent detail");
        await Save("desktop-service-detail.png");
        OpenService(null);await Task.Delay(160);
        if(Rows.Children.Count!=5||OverviewSurface.Visibility!=Visibility.Visible||ResourceArea.Visibility!=Visibility.Visible||DetailBack.Visibility!=Visibility.Collapsed)throw new InvalidOperationException("service route return failed");
        ArrangeService("receiver",0);if(navOrder[0]!="receiver"||!navPins.Contains("receiver"))throw new InvalidOperationException("pin fixture");
        ArrangeService("webdav",1);if(navOrder[0]!="receiver"||navOrder[2]!="webdav")throw new InvalidOperationException("reorder fixture");
        // Exercise the very same production reader/writer against a unique fixture-only path, never user settings.
        var navFixturePath=Path.Combine(AppContext.BaseDirectory,"qa-service-nav-"+Guid.NewGuid().ToString("N")+".json");
        try{
            WriteNavPreferences(navFixturePath,navOrder,navPins);
            var persisted=ReadNavPreferences(navFixturePath);
            if(persisted==null||!persisted[0].SequenceEqual(navOrder)||!persisted[1].SequenceEqual(new[]{"receiver"}))throw new InvalidOperationException("service preference disk roundtrip");
            WriteNavPreferences(navFixturePath,originalOrder,Array.Empty<string>());
            persisted=ReadNavPreferences(navFixturePath);
            if(persisted==null||!persisted[0].SequenceEqual(originalOrder)||persisted[1].Length!=0)throw new InvalidOperationException("service preference atomic replacement");
        }finally{if(File.Exists(navFixturePath))File.Delete(navFixturePath);}
        navOrder.Clear();navOrder.AddRange(originalOrder);navPins.Clear();userServiceOrder=false;lastRows="";Render(sample);
        // Pure synthetic native Proxy statistics: no live key, private request or proxy process touched.
        bool nativeArchiveFixture=false,nativeHlsFixture=false,nativeMediaModalFixture=false;int nativeMediaRequests=0;
        if(managedFixture&&Environment.GetEnvironmentVariable("WD_SYNTHETIC_MEDIA_FIXTURE") is string fixtureFolder){var tested=await NativeMediaFixture.Run(ResourceArea,fixtureFolder);nativeArchiveFixture=tested.Archive;nativeHlsFixture=tested.Hls;nativeMediaRequests=tested.Requests;
            var clipBytes=File.ReadAllBytes(Path.Combine(fixtureFolder,"clip.mp4"));
            var modal=new NativeMediaPanel(()=>null,true,ct=>Task.FromResult(new NativeMediaState(true,true,"synthetic")), (clip,ct)=>Task.FromResult(new NativeArchiveStream(clipBytes.Length,(pos,n,token)=>Task.FromResult(clipBytes.AsSpan((int)pos,n).ToArray()),ct)));
            await modal.AssertFixture(Surface.XamlRoot,new NativeClip("2026-12-23 21:00:00",clipBytes.Length,new string('a',64)),()=>{Render(sample with{Services=sample.Services.Select(s=>s.Id=="obs-camera"?s with{Detail="synthetic refreshed"}:s).ToArray()});});nativeMediaModalFixture=true;}
        bool nativeProxyIngressFixture=false;
        if(managedFixture){
            // Use real native controls/automation, but a synthetic copy sink, never the user's clipboard.
            string? copied=null;
            var nativeIngress=new NativeProxyIngressPanel(v=>copied=v){Width=600,HorizontalAlignment=HorizontalAlignment.Left};
            var now=DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
            var fixtureReceipt=System.Text.Json.JsonSerializer.SerializeToElement(new{publicIngress=new{configured=true,url="https://untrusted.example.invalid/codex/v1",isRealtime=false,verifiedAtUnixMs=now}});
            if(NativeProxyIngresses.Parse(fixtureReceipt,now)!=null)throw new InvalidOperationException("unconfigured external ingress accepted");
            nativeIngress.Show(null,new[]{"synthetic-model","other-model"});
            ResourceArea.Children.Add(nativeIngress);await Task.Delay(350);
            var first=(StackPanel)nativeIngress.Children[3];
            if(first.Children[3] is not TextBox baseField||baseField.Text!="http://127.0.0.1:18451/v1"||first.Children[4] is not Button copyBase)throw new InvalidOperationException("wrong local ingress");
            void InvokeButton(Button button){
                var peer=new Microsoft.UI.Xaml.Automation.Peers.ButtonAutomationPeer(button);
                if(peer.GetPattern(Microsoft.UI.Xaml.Automation.Peers.PatternInterface.Invoke) is not Microsoft.UI.Xaml.Automation.Provider.IInvokeProvider provider)throw new InvalidOperationException("native copy automation unavailable");
                provider.Invoke();
            }
            InvokeButton(copyBase);await Task.Delay(200);
            if(copied!="http://127.0.0.1:18451/v1")throw new InvalidOperationException("wrong local copy");
            var modelCopy=nativeIngress.Children[nativeIngress.Children.Count-1] as Button??throw new InvalidOperationException("model copy missing");
            InvokeButton(modelCopy);await Task.Delay(200);
            if(copied!="synthetic-model")throw new InvalidOperationException("model copy wrong");
            if(nativeIngress.ActualTheme!=ElementTheme.Dark)throw new InvalidOperationException("native public dark");
            await Save("desktop-native-proxy-ingress-dark.png",nativeIngress);
            ThemeChoice.SelectedIndex=1;await Task.Delay(350);
            if(nativeIngress.ActualTheme!=ElementTheme.Light)throw new InvalidOperationException("native public light");
            await Save("desktop-native-proxy-ingress-light.png",nativeIngress);
            ThemeChoice.SelectedIndex=2;
            nativeIngress.Show(null,Array.Empty<string>());await Task.Delay(150);
            if(nativeIngress.Children[2] is not TextBlock unknown||!unknown.Text.Contains("未确认")||
               ((StackPanel)nativeIngress.Children[3]).Children[0] is not TextBlock local||local.Text!="Local host")
                   throw new InvalidOperationException("native public stale fallback");
            nativeProxyIngressFixture=true;ResourceArea.Children.Remove(nativeIngress);
        }
        bool nativeProxyMeterFixture=false;
        if(managedFixture){
            var now=DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
            var fake=new NativeProxyApi((path,fields,ct)=>{
                if(path.EndsWith("/statistics"))return Task.FromResult(System.Text.Json.JsonSerializer.SerializeToElement(new{
                    groups=new[]{new{requests=3,failed=0,inputTokens=100,outputTokens=20,kind="official"}},tips=true,bucketMs=300000,observedModels=new[]{"synthetic"},
                    timeline=new[]{new{at=now-600000,key="legacy-default",model="synthetic",kind="official",totalTokens=40,inputTokens=30,cachedInputTokens=0,outputTokens=10,reasoningOutputTokens=0},new{at=now,key="legacy-default",model="synthetic",kind="official",totalTokens=80,inputTokens=70,cachedInputTokens=0,outputTokens=10,reasoningOutputTokens=0}},
                    accounts=new[]{new{at=now,snapshot=new{five=new{remaining=90,reset=now/1000+1000},week=new{remaining=65,reset=now/1000+10000}}}},
                    quotaHistory=new[]{new{account="qa",observations=2,sampled=false,points=new[]{new{at=now-600000,snapshot=new{five=new{remaining=95,reset=now/1000+1000},week=new{remaining=66,reset=now/1000+10000}}},new{at=now,snapshot=new{five=new{remaining=90,reset=now/1000+1000},week=new{remaining=65,reset=now/1000+10000}}}}}}
                }));
                throw new InvalidOperationException("fixture disallows other requests");
            });
            var meter=new NativeProxyMeterPanel(fake,System.Threading.CancellationToken.None){Width=340,HorizontalAlignment=HorizontalAlignment.Left};
            meter.Inventory(new NativeProxySnapshot(new[]{new NativeProxyKey("legacy-default","Synthetic Key",true,0,0,false,null)},"synthetic","fixture",new[]{"synthetic"},new[]{"low"},new System.Collections.Generic.Dictionary<string,string>()));
            ResourceArea.Children.Add(meter);await meter.Refresh();await Task.Delay(250);
            if(!meter.VerifiedFixture)throw new InvalidOperationException("native Proxy narrow charts");
            meter.Width=600;await Task.Delay(250);if(!meter.VerifiedFixture)throw new InvalidOperationException("native Proxy wide charts");
            nativeProxyMeterFixture=true;await Save("desktop-native-proxy-meter.png",meter.FixtureChart);ResourceArea.Children.Remove(meter);
        }
        if(offscreenIngressQa){
            var fake=new NativeProxyApi((path,fields,ct)=>path.EndsWith("/request-content-detail")?Task.FromResult(System.Text.Json.JsonSerializer.SerializeToElement(new{captureStatus="json",body=new{text="synthetic-body",image="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="}})):throw new InvalidOperationException("synthetic fixture denies external operations"));
            var testAudit=new NativeProxyAuditPanel(fake,System.Threading.CancellationToken.None);
            var testId="00000000-0000-4000-8000-000000000001";
            var row=System.Text.Json.JsonSerializer.SerializeToElement(new{id=testId,keyId="legacy-default",at=DateTimeOffset.UtcNow.ToString("o"),endpoint="/v1/responses",outcome="ok",ms=12,inputTokens=100,outputTokens=2});
            testAudit.Inventory(new NativeProxySnapshot(new[]{new NativeProxyKey("legacy-default","Synthetic Key",true,1,0,false,null)},"synthetic","fixture",new[]{"synthetic"},new[]{"low"},new System.Collections.Generic.Dictionary<string,string>(),null,new[]{row}));
            ResourceArea.Children.Add(testAudit.View);await testAudit.LoadOnOpen();await Task.Delay(150);
            if(!testAudit.VerifiedFixture)throw new InvalidOperationException("native merged audit fixture");
            await Save("desktop-native-audit-fixture.png",testAudit.View);
            ResourceArea.Children.Remove(testAudit.View);
            var detail=new StackPanel();ResourceArea.Children.Add(detail);await testAudit.Detail(testId,detail);
            await Task.Delay(200);await Save("desktop-native-body.png",detail);ResourceArea.Children.Remove(detail);
            await NativeProxyPanel.AssertSettings(ResourceArea,view=>Save("desktop-model-settings.png",view));
            using var synthetic=BigMessages.SyntheticParity();
            var dav=new NativeDavPanel(()=>synthetic,()=>0);
            ResourceArea.Children.Add(dav.View);await dav.AssertSynthetic();await Task.Delay(200);
            await Save("desktop-dav-fixture.png",dav.View);ResourceArea.Children.Remove(dav.View);
            var testTools=new NativeDevicePanel(()=>synthetic,()=>0);testTools.Activate();await testTools.AssertSynthetic();testTools.Close();
            if(testTools.View is not StackPanel tools||tools.Children.Count!=4)throw new InvalidOperationException("native tools layout fixture: clipboard panel and three device cards expected");
            ResourceArea.Children.Add(testTools.View);await Task.Delay(150);await Save("desktop-native-tools-fixture.png",testTools.View);ResourceArea.Children.Remove(testTools.View);
            // Only fabricated events, exercising native mode selection, grouping and date/filter behavior.
            var moment=DateTimeOffset.Now;
            historyRows=new[]{
              new HistoryRow(1,moment.AddMinutes(-4),"Big","文字","已入库","Synthetic sent","chat only",Outgoing:true),
              new HistoryRow(2,moment.AddMinutes(-3),"Flip 2","发布回执","已接收","Synthetic receipt","ack",IsReceipt:true),
              new HistoryRow(3,moment.AddMinutes(-2),"Fixture app","消息","发布","Synthetic notice","notice only",IsNotice:true),
              new HistoryRow(4,moment.AddMinutes(-1),"Fixture app","任务","更新","Synthetic live notice","update",IsNotice:true,NoticeState:"实时")
            };
            SetupHistory();ShowMessageMode(false);
            if(Events.ItemsSource is not HistoryRow[] chatRows||!chatRows.Select(x=>x.Seq).SequenceEqual(new long[]{1})||NoticeFilters.Visibility!=Visibility.Collapsed)throw new InvalidOperationException("native chat separation");
            await Save("desktop-synthetic-chat.png");
            ShowMessageMode(true);
            if(Events.ItemsSource is not HistoryRow[] noticeRows||!noticeRows.Select(x=>x.Seq).SequenceEqual(new long[]{4,3})||ChatComposer.Visibility!=Visibility.Collapsed||string.IsNullOrWhiteSpace(noticeRows[0].GroupHeading))throw new InvalidOperationException("native notice separation/group");
            NoticeOrder.SelectedIndex=1;
            if(Events.ItemsSource is not HistoryRow[] oldest||oldest[0].Seq!=3)throw new InvalidOperationException("native notice sort");
            Flag.SelectedItem="实时";
            if(Events.ItemsSource is not HistoryRow[] filtered||!filtered.Select(x=>x.Seq).SequenceEqual(new long[]{4}))throw new InvalidOperationException("native notice state filter");
            ResetHistory(this,new RoutedEventArgs());
            Day.Date=moment.AddDays(1);EndDay.Date=moment;
            if(Events.ItemsSource is not HistoryRow[] invalid||invalid.Length!=0)throw new InvalidOperationException("native notice date range");
            ResetHistory(this,new RoutedEventArgs());await Save("desktop-synthetic-notices.png");
            if(!managedFixture||!nativeProxyIngressFixture)throw new InvalidOperationException("offscreen ingress fixture missing");
            File.WriteAllText(Path.Combine(AppContext.BaseDirectory,"desktop-ok.json"),System.Text.Json.JsonSerializer.Serialize(new{pid,backendPid,managedFixture,nativeProxyIngressFixture,offscreen=true,syntheticClipboard=true,themeLightDark=true,nativeMergedAudit=true,nativeBodyImage=true,nativeProxyMeterFixture,nativeArchiveFixture,nativeHlsFixture,nativeMediaRequests,nativeMediaModalFixture,gridWidths=new[]{320,640,980,1440},nativeDavLifecycle=true,nativeModelChanges=true,syntheticKeyRoutes=true,nativeDeviceRoutes=true,nativeTools=true,nativeMessageModes=true,nativeNoticeFilters=true,nativeServiceNavigation=true,nativeServicePinAndOrder=true,nativeServicePreferencesPersisted=true}));
            return;
        }
        Navigate(true);
        await Save("desktop-settings.png");
        if(((SolidColorBrush)Surface.Background).Color != Microsoft.UI.Colors.Black) throw new InvalidOperationException("amoled");
        if(!TitleBarMatches(true))throw new InvalidOperationException("native dark titlebar");
        if(NavigationSurface.Background is not SolidColorBrush nav || nav.Color!=Gray(17).Color ||
           OverviewSurface.Background is not SolidColorBrush overview || overview.Color!=Gray(17).Color ||
           SystemBackdrop is not null)
            throw new InvalidOperationException($"amoled sidebar/card/backdrop nav={NavigationSurface.Background?.GetType().Name}/{(NavigationSurface.Background as SolidColorBrush)?.Color} overview={OverviewSurface.Background?.GetType().Name}/{(OverviewSurface.Background as SolidColorBrush)?.Color} backdrop={SystemBackdrop?.GetType().Name}");
        ThemeChoice.SelectedIndex=1;
        await Task.Delay(250);
        if(Surface.ActualTheme!=ElementTheme.Light || ((SolidColorBrush)Surface.Background).Color.R!=250) throw new InvalidOperationException("light");
        if(!TitleBarMatches(false))throw new InvalidOperationException("native light titlebar");
        await Save("desktop-settings-light.png");
        ThemeChoice.SelectedIndex=0;
        await Task.Delay(250);
        if(Surface.RequestedTheme!=ElementTheme.Default) throw new InvalidOperationException("system");
        ThemeChoice.SelectedIndex=2;
        ((OverlappedPresenter)AppWindow.Presenter).Minimize();
        await Task.Delay(600);
        if (AppWindow.IsVisible || !icon.Visible) throw new InvalidOperationException("tray");
        if(managedFixture){if(System.Diagnostics.Process.GetProcessById(backendPid).HasExited)throw new InvalidOperationException("backend stopped in tray");await VerifyFixtureRoute(403);}
        Restore();
        await Task.Delay(400);
        if (!AppWindow.IsVisible || !PostMessage(WinRT.Interop.WindowNative.GetWindowHandle(this), 0x0010, 0, 0)) throw new InvalidOperationException("close");
        await Task.Delay(400);
        if (AppWindow.IsVisible || !icon.Visible) throw new InvalidOperationException("hide");
        if(managedFixture){if(System.Diagnostics.Process.GetProcessById(backendPid).HasExited)throw new InvalidOperationException("backend stopped on hide");await VerifyFixtureRoute(403);}
        Restore();
        await Task.Delay(400);
        await ReadAsync();
        if (!AppWindow.IsVisible || session.ProcessId != pid || current?.Snapshot == state || current?.Snapshot == null) throw new InvalidOperationException("restore");
        File.WriteAllText(Path.Combine(AppContext.BaseDirectory,"desktop-ok.json"),System.Text.Json.JsonSerializer.Serialize(new { pid, services=state.Services.Length, controls=state.Controls.Length, webToggle=true, trayRestore=true, closeToTray=true, backendPid, managedFixture, realRoutes=managedFixture, themes=true, nativeTitleBar=true, catalogCards=5, nestedParity=true, resourceFixture=managedFixture, responsiveColumns=Rows.ColumnDefinitions.Count,nativeProxyIngressFixture,nativeProxyMeterFixture,nativeArchiveFixture,nativeHlsFixture,nativeMediaRequests,nativeMediaModalFixture }));
    }
}










