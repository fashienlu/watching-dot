using System;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace WatchingDot;

internal record Service(string Id, string Name, string Status, string Label, string? Detail, string? ParentId=null, string? Mode=null, bool ControlPending=false);
internal record Snapshot(long At, Service[] Services, string[] Controls);
internal record Reply(bool Ok, bool Web, string? Url, Snapshot? Snapshot, string? Error, string? User, string? Password, long Cursor=0, JsonElement? Ack=null, JsonElement[]? Events=null, bool More=false, long PolicyRev=0, string? LocalOrigin=null, int BackendPid=0, string? DesktopCapability=null, bool HasOlder=false);

internal sealed partial class DesktopSession : IAsyncDisposable
{
    private static readonly JsonSerializerOptions JsonOptions = new(JsonSerializerDefaults.Web);
    private readonly SemaphoreSlim gate = new(1);
    private Process? owned;
    private BigMessages big=new();
    private BigMessages? resource;
    private BigMessages? proxyReader,davReader,mediaReader,toolsReader;
    internal BigMessages? ToolsReader=>toolsReader;
    internal BigMessages? MediaReader=>mediaReader;
    internal BigMessages? ProxyReader=>proxyReader;
    internal BigMessages? DavReader=>davReader;
    internal BigMessages? ResourceReader => resource;
    internal BigMessages Messages => Direct?big:throw new InvalidOperationException();
    internal bool Direct {get;private set;}
    internal string? MessagePeer => Direct?big.Peer:null;
    internal async Task ConnectMessages(){Direct=false;await big.Connect(CancellationToken.None);Direct=true;}
    internal Task<Reply> MessageAsync(object request,CancellationToken ct)=>
        Direct?big.Send(request,ct):throw new InvalidOperationException();
    private bool disposed;
    private bool statusReady;
    public int ProcessId => owned?.Id ?? 0;

    private async Task<Reply> InitializeAsync()
    {
        statusReady=false;
        var directory = Path.Combine(AppContext.BaseDirectory, "backend");
        var utf8 = new UTF8Encoding(false);
        var start = new ProcessStartInfo(Path.Combine(directory, "wd-desktop-host.exe"), "--desktop-session")
        {
            WorkingDirectory = directory, UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true,
            StandardInputEncoding = utf8, StandardOutputEncoding = utf8
        };
        StartupTrace.Mark("host-process-start");
        owned = Process.Start(start) ?? throw new IOException();
        StartupTrace.Mark("host-process-created pid="+owned.Id);
        owned.BeginErrorReadLine();
        var init=await ExchangeAsync(new { op = "init" }); StartupTrace.Mark("host-init ok="+init.Ok+" backendPid="+init.BackendPid); if(init.Ok&&init.LocalOrigin is not null){big.Dispose();big=new BigMessages(init.LocalOrigin);resource?.Dispose();resource=new BigMessages(init.LocalOrigin);proxyReader?.Dispose();proxyReader=new BigMessages(init.LocalOrigin,init.DesktopCapability);davReader?.Dispose();davReader=new BigMessages(init.LocalOrigin);mediaReader?.Dispose();mediaReader=new BigMessages(init.LocalOrigin);toolsReader?.Dispose();toolsReader=new BigMessages(init.LocalOrigin);Direct=false;} return init;
    }
    private async Task<Reply> ExchangeAsync(object message)
    {
        var child = owned ?? throw new IOException();
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(10));
        await child.StandardInput.WriteLineAsync(JsonSerializer.Serialize(message).AsMemory(), timeout.Token);
        await child.StandardInput.FlushAsync(timeout.Token);
        var line = await child.StandardOutput.ReadLineAsync(timeout.Token) ?? throw new EndOfStreamException();
        return JsonSerializer.Deserialize<Reply>(line, JsonOptions) ?? throw new InvalidDataException();
    }

    public async Task<Reply> SendAsync(object message)
    {
        await gate.WaitAsync();
        try
        {
            ObjectDisposedException.ThrowIf(disposed, this);
            if (owned == null || owned.HasExited)
            {
                owned?.Dispose();
                owned = null;
                var init = await InitializeAsync();
                if (!init.Ok) { await StopAsync(false); return init; }
            }
            var reply=await ExchangeAsync(message);
            // The owned server can bind before its first resource/service snapshot.
            // Retry only initial read-only status, never a user mutation; retain the same host.
            var command=JsonSerializer.SerializeToElement(message);
            if(!statusReady && command.TryGetProperty("op",out var op)&&op.GetString()=="status")
            {
                for(int i=0;i<10 && (!reply.Ok||reply.Snapshot==null);i++){
                    await Task.Delay(350);
                    reply=await ExchangeAsync(message);
                }
                statusReady=reply.Ok&&reply.Snapshot!=null;
            }
            return reply;
        }
        catch
        {
            // Never let a delayed response be read as acknowledgement of the next mutation.
            await StopAsync(false);
            throw;
        }
        finally { gate.Release(); }
    }

    private async Task StopAsync(bool requestExit)
    {
        directHost?.Stop();
        if (owned is not { } child) return;
        try
        {
            if (requestExit && !child.HasExited)
            {
                try { await ExchangeAsync(new { op = "exit" }); }
                catch (Exception) { /* EOF is also a documented shutdown signal. */ }
            }
            child.StandardInput.Close();
            if (!child.HasExited)
            {
                try { await child.WaitForExitAsync().WaitAsync(TimeSpan.FromSeconds(4)); }
                catch (TimeoutException)
                {
                    if (!child.HasExited) child.Kill(entireProcessTree: false);
                    await child.WaitForExitAsync();
                }
            }
        }
        finally { child.Dispose(); owned = null; statusReady=false; }
    }

    public async ValueTask DisposeAsync()
    {
        await gate.WaitAsync();
        try { disposed = true; big.Dispose(); resource?.Dispose(); resource=null;proxyReader?.Dispose();proxyReader=null;davReader?.Dispose();davReader=null;mediaReader?.Dispose();mediaReader=null;toolsReader?.Dispose();toolsReader=null; await StopAsync(true); }
        finally { gate.Release(); }
    }
}
