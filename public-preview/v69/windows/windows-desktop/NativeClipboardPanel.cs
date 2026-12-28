using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace WatchingDot;

internal sealed class NativeClipboardPanel
{
    private const string Tag = "WatchingDot.Clipboard.Event.v1";
    private const int Max = 10_000_000;
    private static readonly UTF8Encoding Utf8 = new(false, true);
    [DllImport("user32.dll")] private static extern nint GetForegroundWindow();
    [DllImport("user32.dll")] private static extern uint GetClipboardSequenceNumber();
    private readonly Func<BigMessages?> reader;
    private readonly Func<nint> hwnd;
    private readonly StackPanel root = new() { Spacing = 6 };
    private readonly TextBlock status = new() { TextWrapping = TextWrapping.Wrap };
    private readonly ComboBox peers = new() { Header = "剪贴板同步 · 选择已配对设备" };
    private readonly Button refresh = new() { Content = "刷新配对列表" };
    private readonly Button send = new() { Content = "发送当前剪贴板", IsEnabled = false };
    private readonly ToggleSwitch toggle = new() { Header = "前台同步文本与图片", IsEnabled = false };
    private readonly DispatcherTimer timer = new() { Interval = TimeSpan.FromSeconds(3) };
    private readonly SemaphoreSlim changes = new(1, 1);
    private CancellationTokenSource? lifetime;
    private BigMessages? api;
    private string? device, session, after;
    private bool active, listening, pending, busy;
    private int generation;
    private uint applied;
    internal FrameworkElement View => root;

    internal NativeClipboardPanel(Func<BigMessages?> reader, Func<nint> hwnd)
    {
        this.reader = reader;
        this.hwnd = hwnd;
        root.Children.Add(NativePanelTheme.Attach(peers));
        root.Children.Add(NativePanelTheme.Attach(refresh));
        root.Children.Add(toggle);
        root.Children.Add(NativePanelTheme.Attach(send));
        root.Children.Add(status);
        refresh.Click += async (_, _) => await LoadAsync();
        peers.SelectionChanged += (_, _) => toggle.IsEnabled = peers.SelectedItem != null;
        toggle.Toggled += (_, _) => { if (toggle.IsOn) Start(); else Stop(); };
        timer.Tick += async (_, _) => await PumpAsync();
        send.Click += async (_, _) => { if (Foreground() && session != null) { pending = true; await PumpAsync(); } };
    }

    internal void Activate()
    {
        if (active) return;
        active = true;
        status.Text = "默认关闭。双方开启后仅同步本页在前台时的新复制内容，离开页面即关闭。";
    }
    internal void Close()
    {
        active = false;
        Stop();
        peers.Items.Clear();
        toggle.IsEnabled = false;
    }
    private bool Foreground() => active && hwnd() != 0 && GetForegroundWindow() == hwnd();
    private async Task LoadAsync()
    {
        if (!active || lifetime != null) return;
        int epoch = ++generation;
        peers.Items.Clear();
        refresh.IsEnabled = false;
        try
        {
            var source = reader() ?? throw new InvalidOperationException();
            using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(12));
            var list = await source.PairedDevicesAsync(timeout.Token);
            if (epoch != generation || source != reader()) return;
            foreach (var peer in list)
                peers.Items.Add(new ComboBoxItem { Tag = peer.Id, Content = peer.Label + " · " + peer.Id });
            status.Text = list.Length == 0 ? "暂无已配对设备" : "请选择一台设备并在两端开启同步。";
        }
        catch { if (epoch == generation) status.Text = "无法读取配对列表，请检查 WD 登录状态。"; }
        finally { if (epoch == generation) refresh.IsEnabled = true; }
    }
    private void Start()
    {
        if (!Foreground() || peers.SelectedItem is not ComboBoxItem { Tag: string id } || reader() is not { } source)
        { Stop(); return; }
        generation++;
        api = source;
        device = id;
        lifetime = new();
        peers.IsEnabled = refresh.IsEnabled = false;
        status.Text = "正在确认授权…";
        timer.Start();
        _ = PumpAsync(true);
    }
    private void Listen(bool value)
    {
        send.IsEnabled = value;
        if (!value) pending = false;
        if (listening == value) return;
        if (value) Clipboard.ContentChanged += Changed;
        else Clipboard.ContentChanged -= Changed;
        listening = value;
    }
    private void Stop()
    {
        timer.Stop();
        Listen(false);
        generation++;
        var old = lifetime;
        lifetime = null;
        old?.Cancel();
        old?.Dispose();
        if (api != null && device != null) _ = DisableAsync(api, device, generation);
        api = null;
        device = session = after = null;
        peers.IsEnabled = refresh.IsEnabled = true;
        if (toggle.IsOn) toggle.IsOn = false;
        status.Text = "本机已停止同步。";
    }
    private async Task DisableAsync(BigMessages source, string id, int epoch)
    {
        await changes.WaitAsync();
        try { await source.ClipboardCallAsync(id, CancellationToken.None, new { enabled = false }); }
        catch { if (active && epoch == generation) status.Text = "本机已停止，服务端关闭未确认，请检查连接。"; }
        finally { changes.Release(); }
    }
    private void Changed(object? sender, object args)
    {
        root.DispatcherQueue.TryEnqueue(() =>
        {
            if (Foreground() && listening && GetClipboardSequenceNumber() != applied) pending = true;
        });
    }
    private async Task PumpAsync(bool start = false)
    {
        if (lifetime == null || api == null || device == null || busy && !start) return;
        var ct = lifetime.Token;
        var source = api;
        var id = device;
        int epoch = generation;
        bool Valid() => epoch == generation && source == reader() && !ct.IsCancellationRequested;
        busy = true;
        try
        {
            if (!Valid()) throw new InvalidOperationException();
            if (!Foreground() && !start) { Listen(false); return; }
            await changes.WaitAsync(ct);
            JsonElement state;
            try { state = await source.ClipboardCallAsync(id, ct, start ? new { enabled = true } : null); }
            finally { changes.Release(); }
            if (!Valid()) throw new InvalidOperationException();
            if (state.GetProperty("device").GetString() != id || !state.GetProperty("enabled").GetBoolean())
                throw new InvalidOperationException();
            if (!state.GetProperty("ready").GetBoolean())
            {
                Listen(false);
                session = after = null;
                status.Text = "等待所选设备开启同步。";
                return;
            }
            string key = state.GetProperty("session").GetString()!;
            if (!BigMessages.ClipboardId(key)) throw new InvalidOperationException();
            if (session != key) { pending = false; after = null; session = key; }
            Listen(Foreground());
            if (!listening) return;
            status.Text = "双方已开启。仅此页在前台时同步，最多 10 MB。";
            if (pending)
            {
                pending = false;
                var sequence = GetClipboardSequenceNumber();
                var item = await CaptureAsync(after);
                if (item != null && Valid() && Foreground() && sequence == GetClipboardSequenceNumber())
                {
                    if (state.TryGetProperty("idempotentSend", out var capability) &&
                        capability.ValueKind == JsonValueKind.True && !item.ContainsKey("receivedId"))
                        item["sendId"] = Guid.NewGuid().ToString("N");
                    try { await source.ClipboardCallAsync(id, ct, item, key); }
                    catch (Exception error) when (item.ContainsKey("sendId") &&
                        BigMessages.ClipboardRetryable(error, ct) && Valid() && Foreground() &&
                        sequence == GetClipboardSequenceNumber())
                    {
                        await Task.Delay(250, ct);
                        if (!Valid() || !Foreground() || sequence != GetClipboardSequenceNumber()) throw;
                        await source.ClipboardCallAsync(id, ct, item, key);
                    }
                    if (Valid()) status.Text = "已发送。";
                }
                else if (Valid()) status.Text = "已跳过空白、受保护、不支持或已同步的内容。";
                return;
            }
            var before = GetClipboardSequenceNumber();
            var incoming = (await source.ClipboardCallAsync(id, ct, null, key, after)).GetProperty("clipboard");
            if (incoming.ValueKind == JsonValueKind.Null || !Valid() || !Foreground()) return;
            string eventId = incoming.GetProperty("id").GetString()!;
            if (eventId == after) return;
            if (!BigMessages.ClipboardId(eventId) || incoming.GetProperty("origin").GetString() != id)
                throw new InvalidOperationException();
            var data = await DecodeAsync(incoming);
            if (!Valid() || !Foreground() || pending || before != GetClipboardSequenceNumber()) return;
            if (incoming.GetProperty("expiresAt").GetInt64() <= DateTimeOffset.UtcNow.ToUnixTimeSeconds()) return;
            data.SetData(Tag, eventId);
            if (!Clipboard.SetContentWithOptions(data, new ClipboardContentOptions { IsAllowedInHistory = false, IsRoamable = false }))
                throw new InvalidOperationException();
            applied = GetClipboardSequenceNumber();
            after = eventId;
            status.Text = "已接收。";
        }
        catch
        {
            if (epoch == generation) { Stop(); status.Text = "同步已停止，请检查设备授权、格式和连接。"; }
        }
        finally { if (epoch == generation || lifetime == null) busy = false; }
    }

    private static async Task<Dictionary<string, string>?> CaptureAsync(string? receivedId)
    {
        var data = Clipboard.GetContent();
        if (data.Contains("ExcludeClipboardContentFromMonitorProcessing") || data.Contains("CanIncludeInClipboardHistory") ||
            data.Contains("CanUploadToCloudClipboard")) return null;
        // Never re-encode an applied image or forward a tag to a different paired device.
        if (data.Contains(Tag))
        {
            if (receivedId == null || !data.Contains(StandardDataFormats.Text) ||
                (await data.GetDataAsync(Tag)) as string != receivedId) return null;
            var existing = Utf8.GetBytes(await data.GetTextAsync());
            if (existing.Length is 0 or > Max) return null;
            return new Dictionary<string,string> { ["kind"] = "text", ["mime"] = "text/plain", ["bytes"] = Convert.ToBase64String(existing), ["receivedId"] = receivedId };
        }
        if (data.Contains(StandardDataFormats.Bitmap))
        {
            using var input = await (await data.GetBitmapAsync()).OpenReadAsync();
            if (input.Size is 0 or > 80_000_000) return null;
            var decoder = await BitmapDecoder.CreateAsync(input);
            CheckDimensions(decoder);
            using var bitmap = await decoder.GetSoftwareBitmapAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied);
            using var output = new InMemoryRandomAccessStream();
            var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, output);
            encoder.SetSoftwareBitmap(bitmap);
            await encoder.FlushAsync();
            if (output.Size is 0 or > Max) return null;
            using var stream = new DataReader(output.GetInputStreamAt(0));
            var image = new byte[(int)output.Size];
            if (await stream.LoadAsync((uint)image.Length) != image.Length) return null;
            stream.ReadBytes(image);
            return new Dictionary<string,string> { ["kind"] = "image", ["mime"] = "image/png", ["bytes"] = Convert.ToBase64String(image) };
        }
        if (!data.Contains(StandardDataFormats.Text)) return null;
        var text = await data.GetTextAsync();
        if (text.Contains('\0') || text.Length is 0 or > Max || Utf8.GetByteCount(text) > Max) return null;
        return new Dictionary<string,string> { ["kind"] = "text", ["mime"] = "text/plain", ["bytes"] = Convert.ToBase64String(Utf8.GetBytes(text)) };
    }
    private static void CheckDimensions(BitmapDecoder decoder)
    {
        if ((ulong)decoder.PixelWidth * decoder.PixelHeight is 0 or > 16_000_000)
            throw new InvalidOperationException();
    }
    private static async Task<DataPackage> DecodeAsync(JsonElement item)
    {
        var data = new DataPackage();
        var bytes = item.GetProperty("bytes").GetBytesFromBase64();
        if (bytes.Length is 0 or > Max) throw new InvalidOperationException();
        var kind = item.GetProperty("kind").GetString();
        var mime = item.GetProperty("mime").GetString();
        if (kind == "text" && mime == "text/plain")
        {
            var text = Utf8.GetString(bytes);
            if (text.Contains('\0')) throw new InvalidOperationException();
            data.SetText(text);
        }
        else if (kind == "image" && mime is "image/png" or "image/jpeg" or "image/gif" or "image/webp")
        {
            using var stream = new InMemoryRandomAccessStream();
            using (var writer = new DataWriter(stream))
            {
                writer.WriteBytes(bytes);
                await writer.StoreAsync();
                writer.DetachStream();
            }
            stream.Seek(0);
            var decoder = await BitmapDecoder.CreateAsync(stream);
            CheckDimensions(decoder);
            stream.Seek(0);
            data.SetBitmap(RandomAccessStreamReference.CreateFromStream(stream.CloneStream()));
        }
        else throw new InvalidOperationException();
        return data;
    }
}
