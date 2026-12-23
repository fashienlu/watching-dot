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
    private readonly DispatcherTimer notice = new() { Interval = TimeSpan.FromSeconds(3) };
    private readonly bool capture = Environment.GetCommandLineArgs().Contains("--verify-desktop");
    private bool exiting, busy, updatingSwitch, loaded, narrow;
    private string? lastRows;
    private Reply? current;

    internal MainWindow(DesktopSession ownedSession)
    {
        session=ownedSession;
        StartupTrace.Mark("window-constructor");
        InitializeComponent();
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
        menu.Items.Add("打开 Watching Dot", null, (_, _) => DispatcherQueue.TryEnqueue(Restore));
        menu.Items.Add("退出", null, (_, _) => DispatcherQueue.TryEnqueue(async () => await QuitAsync()));
        icon = new Forms.NotifyIcon
        {
            Icon = new System.Drawing.Icon(path, 32, 32), Text = "Watching Dot",
            Visible = true, ContextMenuStrip = menu
        };
        icon.DoubleClick += (_, _) => DispatcherQueue.TryEnqueue(Restore);
        AppWindow.Closing += OnClosing;
        AppWindow.Changed += (window, _) => {
            if (!exiting && window.IsVisible && window.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized })
                window.Hide();
        };
        notice.Tick += (_, _) => { notice.Stop(); Toast.IsOpen = false; };
        poll.Tick += async (_, _) => { if (!busy && !exiting) { if(AppWindow.IsVisible)await ReadAsync(); if(AppWindow.IsVisible||ReceivePopups.IsOn)await RefreshHistoryAsync(); } };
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
        else poll.Start();
    }

    private void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (exiting) return;
        args.Cancel = true;
        sender.Hide();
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
        poll.Stop();
        notice.Stop();
        Surface.IsHitTestVisible = false;
        try { await session.DisposeAsync(); }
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
        if (await ConfirmAsync("退出 Watching Dot？", "仅结束桌面宿主。Big 服务和浏览器继续运行。", "退出"))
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
    private void ShowServices(object sender, RoutedEventArgs e) => Navigate(false);
    private void ShowSettings(object sender, RoutedEventArgs e) => Navigate(true);
    private async void OnRefresh(object sender, RoutedEventArgs e) => await ReadAsync();

    private Button? selectedNav;
    private bool themeReady;
    private static string ThemePath => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"WatchingDot","desktop-theme.txt");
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
    private void PaintTheme()
    {
        var dark=Surface.ActualTheme==ElementTheme.Dark;
        Surface.Background=Gray(dark?(byte)0:(byte)250);
        if(selectedNav is not null) SelectNav(selectedNav);
    }
    private void SelectNav(Button active)
    {
        selectedNav=active;
        var dark=Surface.ActualTheme==ElementTheme.Dark;
        foreach(var button in new[]{ServicesNav,HistoryNav,SettingsNav}){
            button.Background = button==active ? Gray(dark?(byte)220:(byte)35) : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            if(button==active) button.Foreground=Gray(dark?(byte)15:(byte)255);
            else button.ClearValue(Control.ForegroundProperty);
        }
    }

    private void Navigate(bool settings)
    {
        if (narrow) Layout.IsPaneOpen = false;
        History.Visibility = Visibility.Collapsed;
        Body.Visibility = Visibility.Visible;
        HistoryNav.Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        HistoryNav.ClearValue(Control.ForegroundProperty);
        PageTitle.Text = settings ? "设置" : "服务总览";
        Settings.Visibility = settings ? Visibility.Visible : Visibility.Collapsed;
        Overview.Visibility = settings ? Visibility.Collapsed : Visibility.Visible;
        SelectNav(settings ? SettingsNav : ServicesNav);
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

    private void SetWeb(bool enabled, string? url)
    {
        updatingSwitch = true;
        try { WebSwitch.IsOn = enabled; }
        finally { updatingSwitch = false; }
        Endpoint.Visibility = enabled ? Visibility.Visible : Visibility.Collapsed;
        var address = enabled && Uri.TryCreate(url, UriKind.Absolute, out var uri) && uri.Scheme == "https"
                      && (uri.AbsoluteUri == "https://wd-example.invalid/wd" || capture && uri.AbsoluteUri=="https://127.0.0.1:19446/wd") ? uri : null;
        Address.NavigateUri = address;
        Address.Content = address?.AbsoluteUri ?? "Big 入口不可用";
    }

    private async void OnWebChanged(object sender, RoutedEventArgs e)
    {
        if (updatingSwitch || !loaded || busy || current == null) return;
        var enabled = WebSwitch.IsOn;
        await RequestAsync(new { op = "web", enabled }, enabled ? "Web 控制台已开启" : "Web 控制台已关闭");
    }

    private static bool Running(Service s) => s.Status is "running" or "healthy";
    private static bool Idle(Service s) => s.Status is "stopped" or "inactive" or "disabled";
    private void Render(Snapshot state)
    {
        Updated.Text = "更新于 " + DateTimeOffset.FromUnixTimeMilliseconds(state.At).ToLocalTime().ToString("HH:mm:ss");
        Healthy.Text = state.Services.Count(Running).ToString();
        Stopped.Text = state.Services.Count(Idle).ToString();
        Errors.Text = state.Services.Count(s => !Running(s) && !Idle(s)).ToString();
        Rows.IsHitTestVisible = true;
        var fingerprint = System.Text.Json.JsonSerializer.Serialize(new { state.Controls, state.Services });
        if (lastRows == fingerprint) return;
        lastRows = fingerprint;
        Rows.Children.Clear();
        foreach (var service in state.Services)
        {
            var grid = new Grid { Padding = new Thickness(0, 16, 0, 16), RowSpacing = 12 };
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.ColumnDefinitions.Add(new ColumnDefinition());
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var heading = new TextBlock { Text = service.Name, FontSize = 17, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap };
            grid.Children.Add(heading);
            var badge = new TextBlock { Text = service.Label, VerticalAlignment = VerticalAlignment.Center, Opacity = 0.82 };
            Grid.SetColumn(badge, 1);
            grid.Children.Add(badge);
            var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            Grid.SetRow(actions, 1);
            Grid.SetColumnSpan(actions, 2);
            foreach (var (operation, label) in new[] { ("start", "启动"), ("stop", "关闭"), ("restart", "重启") })
            {
                bool allowed = state.Controls.Contains(service.Id);
                bool compatible = operation == "start" ? Idle(service) : Running(service);
                var button = new Button { Content = label, IsEnabled = allowed && compatible, MinHeight = 40, MinWidth = 62, CornerRadius = new CornerRadius(10) };
                ToolTipService.SetToolTip(button, !allowed ? "当前账户无控制权限" : !compatible ? "当前状态不支持此操作" : label + service.Name);
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button, label + service.Name);
                button.Click += async (_, _) => await ActAsync(service, operation, label);
                actions.Children.Add(button);
            }
            var details = new Button { Content = "详情", MinHeight = 40, CornerRadius = new CornerRadius(10) };
            details.Flyout = new Flyout { Content = new TextBlock { MaxWidth = 300, TextWrapping = TextWrapping.Wrap,
                Text = $"{service.Name} · {service.Label}\n{service.Detail ?? "未提供其他参数"}\n" +
                    (state.Controls.Contains(service.Id) ? "仅可执行当前状态允许的操作。" : "只读 · 当前会话无控制权限。") } };
            actions.Children.Add(details);
            grid.Children.Add(actions);
            Rows.Children.Add(new Border { BorderThickness = new Thickness(0, 1, 0, 0),
                BorderBrush = new SolidColorBrush(Windows.UI.Color.FromArgb(48, 127, 140, 155)), Child = grid });
        }
    }

    private async Task ActAsync(Service service, string operation, string label)
    {
        if (busy || exiting || current == null) return;
        if (capture || !await ConfirmAsync($"{label}{service.Name}？", "将操作 Big 上的实际服务，当前连接可能中断。", label)) return;
        if (current?.Snapshot?.Controls.Contains(service.Id) != true) { Fail("权限已变化，请刷新。"); return; }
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
    private async Task VerifyFixtureRoute(int expected) { using var h=BigMessages.LocalTls(new Uri("https://127.0.0.1:19446/"),new System.Net.CookieContainer(),true);using var c=new System.Net.Http.HttpClient(h){Timeout=TimeSpan.FromSeconds(5)};using var r=await c.GetAsync("https://127.0.0.1:19446/wd");if((int)r.StatusCode!=expected)throw new InvalidOperationException("unexpected fixture web status "+(int)r.StatusCode);if(expected==307&&r.Headers.Location?.AbsoluteUri!="https://wd-example.invalid/wd")throw new InvalidOperationException("canonical route mismatch"); }
    private async Task VerifyAsync()
    {
        for(int i=0;i<5 && (current?.Snapshot==null||current.Snapshot.Services.Length==0);i++){await Task.Delay(500);await ReadAsync();}
        var state = current?.Snapshot ?? throw new InvalidDataException("fixture initialization failed: "+Problem.Message);
        int pid = session.ProcessId;
        if (state.Services.Length == 0 || pid == 0) throw new InvalidDataException();
        Navigate(true);
        int backendPid=current?.BackendPid??0;
        bool managedFixture=backendPid>0 && current?.Url=="https://127.0.0.1:19446/wd";
        if(managedFixture) {
            if (Address.NavigateUri?.AbsoluteUri!="https://127.0.0.1:19446/wd" || !WebSwitch.IsOn) throw new InvalidOperationException("initial managed web");
            await VerifyFixtureRoute(307);
            WebSwitch.IsOn=false;
            await WaitFixtureToggle(false);
            await VerifyFixtureRoute(403);
            if (Address.NavigateUri!=null || current?.BackendPid!=backendPid) throw new InvalidOperationException("off owned state");
            WebSwitch.IsOn=true;
            await WaitFixtureToggle(true);
            await VerifyFixtureRoute(307);
            WebSwitch.IsOn=false;
            await WaitFixtureToggle(false);
            await VerifyFixtureRoute(403);
        } else {
            await RequestAsync(new { op="web", enabled=true });
            if (Address.NavigateUri?.AbsoluteUri != "https://wd-example.invalid/wd") throw new InvalidDataException();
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
        await Save("desktop-settings.png");
        if(((SolidColorBrush)Surface.Background).Color != Microsoft.UI.Colors.Black) throw new InvalidOperationException("amoled");
        ThemeChoice.SelectedIndex=1;
        await Task.Delay(250);
        if(Surface.ActualTheme!=ElementTheme.Light || ((SolidColorBrush)Surface.Background).Color.R!=250) throw new InvalidOperationException("light");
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
        File.WriteAllText(Path.Combine(AppContext.BaseDirectory,"desktop-ok.json"),System.Text.Json.JsonSerializer.Serialize(new { pid, services=state.Services.Length, controls=state.Controls.Length, webToggle=true, trayRestore=true, closeToTray=true, backendPid, managedFixture, realRoutes=managedFixture, themes=true }));
    }
}
