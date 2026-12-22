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

    private readonly DesktopSession session = new();
    private readonly Forms.NotifyIcon icon;
    private readonly DispatcherTimer poll = new() { Interval = TimeSpan.FromSeconds(5) };
    private readonly DispatcherTimer notice = new() { Interval = TimeSpan.FromSeconds(3) };
    private readonly bool capture = Environment.GetCommandLineArgs().Contains("--preview-captures");
    private bool exiting, busy, updatingSwitch, loaded, narrow;
    private string? username, password, lastRows;
    private Reply? current;

    public MainWindow()
    {
        InitializeComponent();
        SetupHistory();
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
            Icon = new System.Drawing.Icon(path, 32, 32), Text = "Watching Dot · 预览",
            Visible = true, ContextMenuStrip = menu
        };
        icon.DoubleClick += (_, _) => DispatcherQueue.TryEnqueue(Restore);
        AppWindow.Closing += OnClosing;
        notice.Tick += (_, _) => { notice.Stop(); Toast.IsOpen = false; };
        poll.Tick += async (_, _) => { if (!busy && !exiting) { if(AppWindow.IsVisible)await ReadAsync(); if(AppWindow.IsVisible||ReceivePopups.IsOn)await RefreshHistoryAsync(); } };
    }

    private async void OnLoaded(object sender, RoutedEventArgs e)
    {
        if (loaded) return;
        loaded = true;
        await Task.Yield();
        Navigate(false);
        await ReadAsync();
        if (exiting) return;
        if (capture)
        {
            try { await VerifyAsync(); }
            catch (Exception error) { File.WriteAllText(Path.Combine(AppContext.BaseDirectory,"capture-failure.txt"),error.GetType().Name + error.StackTrace); Environment.ExitCode = 2; }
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
        AppWindow.Show();
        if (AppWindow.Presenter is OverlappedPresenter p && p.State == OverlappedPresenterState.Minimized) p.Restore();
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
        if (await ConfirmAsync("退出 Watching Dot？", "将关闭本次桌面会话和它启动的后台及浏览器入口。", "退出"))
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
        var selected = new SolidColorBrush(Windows.UI.Color.FromArgb(255, 23, 105, 220));
        var plain = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        ServicesNav.Background = settings ? plain : selected;
        SettingsNav.Background = settings ? selected : plain;
        Button active = settings ? SettingsNav : ServicesNav;
        active.Foreground = new SolidColorBrush(Microsoft.UI.Colors.White);
        (settings ? ServicesNav : SettingsNav).ClearValue(Control.ForegroundProperty);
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
            if (!response.Web) { username = password = null; }
            else if (response.Password != null) { username = response.User; password = response.Password; }
            SetWeb(response.Web, response.Url);
            Render(response.Snapshot);
            if (success != null || !Problem.IsOpen || Problem.Title == "后台连接中断") Problem.IsOpen = false;
            if (success != null) Notify(success);
        }
        catch (Exception)
        {
            if (!exiting) Fail("请确认 backend 目录包含配套的预览程序。操作没有自动重发。", true);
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
            username = password = null;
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
                      && uri.IsLoopback && string.IsNullOrEmpty(uri.UserInfo) ? uri : null;
        Address.NavigateUri = address;
        Address.Content = address?.AbsoluteUri ?? "本机入口不可用";
        Fingerprint.Text = enabled ? session.Fingerprint : "";
        Credentials.IsEnabled = !string.IsNullOrEmpty(password);
    }

    private async void OnWebChanged(object sender, RoutedEventArgs e)
    {
        if (updatingSwitch || !loaded || busy || current == null) return;
        var enabled = WebSwitch.IsOn;
        await RequestAsync(new { op = "web", enabled }, enabled ? "已开启本机控制台" : "已关闭浏览器入口");
    }

    private async void ShowCredentials(object sender, RoutedEventArgs e)
    {
        if (current?.Web != true || password == null || capture) return;
        var text = new TextBlock { IsTextSelectionEnabled = true, TextWrapping = TextWrapping.Wrap,
            Text = $"用户名　{username}\n临时口令　{password}\n\n请勿分享，关闭浏览器入口后失效。" };
        await new ContentDialog { XamlRoot = Surface.XamlRoot, Title = "本机临时登录", Content = text, CloseButtonText = "关闭" }.ShowAsync();
        text.Text = "";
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
        if (operation != "start" && !await ConfirmAsync($"{label}{service.Name}？", "当前连接可能中断。本次预览只操作合成服务。", label)) return;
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

    private async Task VerifyAsync()
    {
        if (current?.Snapshot?.Services.Length is not > 0 || current.Web) throw new InvalidDataException();
        var folder = await StorageFolder.GetFolderFromPathAsync(AppContext.BaseDirectory.TrimEnd('\\'));
        async Task Save(string name, FrameworkElement? element = null)
        {
            await Task.Delay(600);
            var bitmap = new RenderTargetBitmap();
            var target=element??Surface; await bitmap.RenderAsync(target, (int)(target.ActualWidth * 1.25), (int)(target.ActualHeight * 1.25));
            var file = await folder.CreateFileAsync(name, CreationCollisionOption.ReplaceExisting);
            using var stream = await file.OpenAsync(FileAccessMode.ReadWrite);
            var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream);
            var pixels = await bitmap.GetPixelsAsync();
            byte[] bytes = new byte[pixels.Length];
            using (var reader = Windows.Storage.Streams.DataReader.FromBuffer(pixels)) reader.ReadBytes(bytes);
            encoder.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied, (uint)bitmap.PixelWidth,
                 (uint)bitmap.PixelHeight, 96, 96, bytes);
            await encoder.FlushAsync();
        }
        Surface.RequestedTheme = ElementTheme.Light;
        Layout.IsPaneOpen = true;
        await Save("services.png");
        ShowHistory(this, new RoutedEventArgs());
        Query.Text = "路线";
        await Task.Delay(200);
        if (Events.Items.Count != 1) throw new InvalidDataException();
        ResetHistory(this, new RoutedEventArgs());
        await Save("messages.png");
        await NoticeDialog(panel=>Save("sender.png",panel));
        Navigate(true);
        await Save("settings.png");
        Surface.RequestedTheme = ElementTheme.Dark;
        Layout.IsPaneOpen = false;
        await Save("dark.png");
        int processId = session.ProcessId;
        await RequestAsync(new { op = "web", enabled = true });
        if (current?.Web != true || string.IsNullOrEmpty(password) || Address.NavigateUri == null) throw new InvalidDataException();
        await RequestAsync(new { op = "web", enabled = false });
        if (current?.Web != false || session.ProcessId != processId) throw new InvalidDataException();
        AppWindow.Hide();
        Restore();
        await ReadAsync();
        if (current == null || session.ProcessId != processId) throw new InvalidDataException();
        await Windows.Storage.FileIO.WriteTextAsync(await folder.CreateFileAsync("capture-ok.txt", CreationCollisionOption.ReplaceExisting), "status, web enabled, credentials present, web disabled, restored same backend");
    }
}
