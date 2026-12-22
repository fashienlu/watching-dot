using System;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace WatchingDot;

internal record Service(string Id, string Name, string Status, string Label, string? Detail);
internal record Snapshot(long At, Service[] Services, string[] Controls);
internal record Reply(bool Ok, bool Web, string? Url, Snapshot? Snapshot, string? Error, string? User, string? Password, long Cursor=0, JsonElement? Ack=null, JsonElement[]? Events=null, bool More=false, long PolicyRev=0);

internal sealed class DesktopSession : IAsyncDisposable
{
    private static readonly JsonSerializerOptions JsonOptions = new(JsonSerializerDefaults.Web);
    private readonly SemaphoreSlim gate = new(1);
    private Process? owned;
    private readonly BigMessages big=new();
    internal BigMessages Messages => Direct?big:throw new InvalidOperationException();
    internal bool Direct {get;private set;}
    internal string? MessagePeer => Direct?big.Peer:Environment.GetEnvironmentVariable("WD_FLIP2_PEER_ID");
    internal async Task ConnectMessages(){Direct=true;await big.Connect(CancellationToken.None);}
    internal Task<Reply> MessageAsync(object request,CancellationToken ct)=>
        Direct?big.Send(request,ct):SendAsync(request).WaitAsync(ct);
    private bool disposed;
    public string Fingerprint { get; private set; } = "";
    internal byte[] Certificate { get; private set; } = Array.Empty<byte>();
    public int ProcessId => owned?.Id ?? 0;

    private async Task<Reply> InitializeAsync()
    {
        var directory = Path.Combine(AppContext.BaseDirectory, "backend");
        var utf8 = new UTF8Encoding(false);
        var start = new ProcessStartInfo(Path.Combine(directory, "watching-dot.exe"), "--desktop-preview")
        {
            WorkingDirectory = directory, UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true,
            StandardInputEncoding = utf8, StandardOutputEncoding = utf8
        };
        if(Array.IndexOf(Environment.GetCommandLineArgs(),"--preview-captures")>=0)
            start.Environment["LOCALAPPDATA"]=Directory.CreateTempSubdirectory("wd-desktop-capture-").FullName;
        using var rsa = RSA.Create(2048);
        var request = new CertificateRequest("CN=localhost", rsa, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1);
        var san = new SubjectAlternativeNameBuilder();
        san.AddDnsName("localhost");
        san.AddIpAddress(IPAddress.Loopback);
        request.CertificateExtensions.Add(san.Build());
        request.CertificateExtensions.Add(new X509BasicConstraintsExtension(false, false, 0, true));
        request.CertificateExtensions.Add(new X509EnhancedKeyUsageExtension(new OidCollection { new("1.3.6.1.5.5.7.3.1") }, false));
        var now = DateTimeOffset.UtcNow;
        using var cert = request.CreateSelfSigned(now.AddMinutes(-5), now.AddDays(7));
        Certificate = cert.RawData;
        Fingerprint = cert.GetCertHashString(HashAlgorithmName.SHA256);
        owned = Process.Start(start) ?? throw new IOException();
        owned.BeginErrorReadLine(); // Drain without retaining or displaying sensitive output.
        var key = rsa.ExportPkcs8PrivateKey();
        try
        {
            return await ExchangeAsync(new { op = "init", cert = cert.RawData, key });
        }
        finally { CryptographicOperations.ZeroMemory(key); }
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
            return await ExchangeAsync(message);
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
        finally { child.Dispose(); owned = null; }
    }

    public async ValueTask DisposeAsync()
    {
        await gate.WaitAsync();
        try { disposed = true; big.Dispose(); await StopAsync(true); }
        finally { gate.Release(); }
    }
}
