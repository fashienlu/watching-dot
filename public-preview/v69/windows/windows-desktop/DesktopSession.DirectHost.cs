using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Security;
using System.Net.Sockets;
using System.Security.Authentication;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using WatchingDot.Direct;
using Wire=WatchingDot.Direct.Direct;

namespace WatchingDot;
internal sealed partial class DesktopSession
{
    // One physical owner selection, one managed host process, one one-hour key.
    // No discovery broadcasts, public binds, TLS tickets or background service.
    internal sealed class DirectHost
    {
        private readonly DesktopSession owner;
        private readonly Process child;
        private readonly BigMessages reader;
        private readonly Func<string,SslStream,CancellationToken,Task> confirm;
        private readonly Action<string> report;
        private readonly CancellationTokenSource life=new(TimeSpan.FromHours(1));
        private readonly string session=Convert.ToHexString(RandomNumberGenerator.GetBytes(32)).ToLowerInvariant();
        private string pin="";
        private int backend;
        private readonly SemaphoreSlim mutations=new(1,1);
        private DirectSelection? selection;
        private bool revoked;
        internal string Device {get;}
        internal CancellationToken Token {get;}
        internal DirectHost(DesktopSession owner,string device,Func<string,SslStream,CancellationToken,Task> confirm,Action<string> report){
            this.owner=owner;
            this.confirm=confirm;
            this.report=report;
            Device=device;
            child=owner.owned??throw new IOException();
            reader=owner.ToolsReader is {IsDirectFixture:true} r?r:throw new UnauthorizedAccessException();
            Token=life.Token;
        }
        internal void Stop(){try{life.Cancel();}catch(ObjectDisposedException){}}
        private async Task<JsonElement> Command(string action,object? data,CancellationToken ct){
            await owner.gate.WaitAsync(ct).ConfigureAwait(false);
            try{
                ct.ThrowIfCancellationRequested();
                if(owner.disposed || child!=owner.owned || child.HasExited || owner.ToolsReader!=reader ||
                   owner.directHost!=this || !reader.IsDirectFixture)throw new UnauthorizedAccessException();
                var seq=Guid.NewGuid().ToString("N");
                var job=new {seq,action,device=Device,id=session,pin,data};
                var response=await owner.ExchangeAsync(new {op="direct-lease",job}).ConfigureAwait(false);
                if(!response.Ok || response.BackendPid<=0 || backend!=0 && backend!=response.BackendPid ||
                   response.Ack is not JsonElement ack || ack.GetProperty("seq").GetString()!=seq ||
                   !ack.GetProperty("ok").GetBoolean())throw new UnauthorizedAccessException();
                backend=response.BackendPid;
                return ack.GetProperty("ticket").Clone();
            }finally{owner.gate.Release();}
        }
        private sealed record Registration(string Nonce,string Binding,string Certificate,bool Active);
        private async Task<Registration> Inspect(CancellationToken ct){
            var t=await Command("inspect",null,ct);
            if(t.ValueKind!=JsonValueKind.Object || t.GetProperty("device").GetString()!=Device ||
               t.GetProperty("expires").GetInt64()<=DateTimeOffset.UtcNow.ToUnixTimeSeconds())throw new UnauthorizedAccessException();
            return new(t.GetProperty("nonce").GetString()!,t.GetProperty("binding").GetString()!,
                       t.GetProperty("certificate").GetString()!,t.GetProperty("active").GetBoolean());
        }
        internal async Task RevokeAsync(){
            var r=await Inspect(Token);
            await owner.RevokeEnrollmentAsync(Device,r.Nonce,r.Binding,Token);
            revoked=true;
            Stop();
        }
        internal async Task OfferAsync(string[]? files){
            await mutations.WaitAsync(Token);
            try{
                if(!(await Inspect(Token)).Active)throw new UnauthorizedAccessException();
                DirectSelection? next=files==null?null:await Task.Run(()=>DirectSelection.Prepare(files,Token),Token);
                try{
                    await Command("offer",next?.Metadata,Token);
                    var previous=selection;
                    selection=next;
                    next=null;
                    previous?.Dispose();
                }finally{next?.Dispose();}
            }finally{mutations.Release();}
        }
        private static int Route(IPAddress a) => a.GetAddressBytes() switch {
            [192,168,3,>0 and <255] => 1,
            [100,>=64 and <=127,_,_] => 2,
            _ => 0
        };
        private static X509Certificate2 Certificate(CngKey key){
            using var signer=new ECDsaCng(key);
            var request=new CertificateRequest("CN=wd-direct.local",signer,HashAlgorithmName.SHA256);
            var san=new SubjectAlternativeNameBuilder();
            san.AddDnsName("wd-direct.local");
            request.CertificateExtensions.Add(san.Build());
            request.CertificateExtensions.Add(new X509BasicConstraintsExtension(false,false,0,true));
            request.CertificateExtensions.Add(new X509KeyUsageExtension(X509KeyUsageFlags.DigitalSignature,true));
            request.CertificateExtensions.Add(new X509EnhancedKeyUsageExtension(new OidCollection{new Oid("1.3.6.1.5.5.7.3.1")},false));
            var now=DateTimeOffset.UtcNow;
            return request.CreateSelfSigned(now.AddMinutes(-2),now.AddMinutes(62));
        }
        internal async Task RunAsync(){
            if(Interlocked.CompareExchange(ref owner.directHost,this,null)!=null)throw new InvalidOperationException();
            var sockets=new List<Socket>();
            CngKey? key=null;
            bool attempted=false;
            try{
                if(!(await reader.PairedDevicesAsync(Token)).Any(x=>x.Id==Device))throw new UnauthorizedAccessException();
                int port=0;
                var addresses=new List<string>();
                foreach(var address in NetworkInterface.GetAllNetworkInterfaces().Where(n=>n.OperationalStatus==OperationalStatus.Up)
                    .SelectMany(n=>n.GetIPProperties().UnicastAddresses).Select(x=>x.Address)
                    .Where(a=>Route(a)!=0).Distinct().OrderBy(Route).Take(8)){
                    Token.ThrowIfCancellationRequested();
                    var socket=new Socket(AddressFamily.InterNetwork,SocketType.Stream,ProtocolType.Tcp){ExclusiveAddressUse=true};
                    try{socket.Bind(new IPEndPoint(address,port));}
                    catch(SocketException){socket.Dispose();continue;}
                    sockets.Add(socket);
                    port=((IPEndPoint)socket.LocalEndPoint!).Port;
                    addresses.Add(address.ToString());
                }
                if(sockets.Count==0 || port<1024)throw new IOException("无可用私网地址");
                key=CngKey.Create(CngAlgorithm.ECDsaP256,"WD-Direct-"+Guid.NewGuid().ToString("N"),
                    new CngKeyCreationParameters{Provider=CngProvider.MicrosoftSoftwareKeyStorageProvider,
                        ExportPolicy=CngExportPolicies.None,KeyUsage=CngKeyUsages.Signing});
                if(key.ExportPolicy!=CngExportPolicies.None)throw new CryptographicException();
                using var cert=Certificate(key);
                pin=cert.GetCertHashString(HashAlgorithmName.SHA256);
                attempted=true;
                await Command("publish",new {certificate=Convert.ToBase64String(cert.RawData),port,addresses},Token);
                Token.ThrowIfCancellationRequested();
                foreach(var socket in sockets)socket.Listen(4);
                report("已开启，最长一小时。请在所选手机上申请配对。离开设备页将停止直传。");
                await Task.WhenAll(sockets.Select(s=>Listen(s,cert)));
            }finally{
                Stop();
                foreach(var socket in sockets)socket.Dispose();
                try{
                    if(attempted && !revoked)await Command("withdraw",null,CancellationToken.None);
                }finally{
                    try{
                        await mutations.WaitAsync();
                        try{selection?.Dispose();selection=null;}finally{mutations.Release();}
                    }finally{
                        Interlocked.CompareExchange(ref owner.directHost,null,this);
                        life.Dispose();
                        if(key!=null){try{key.Delete();}finally{key.Dispose();}}
                    }
                }
            }
        }
        private async Task Listen(Socket socket,X509Certificate2 cert){
            try{
                while(!Token.IsCancellationRequested){
                    using var client=await socket.AcceptAsync(Token);
                    if(client.RemoteEndPoint is not IPEndPoint from || Route(from.Address)!=Route(((IPEndPoint)socket.LocalEndPoint!).Address))continue;
                    try{
                        using var cancel=Token.Register(client.Dispose);
                        await Handle(client,cert);
                    }catch(Exception) when(!Token.IsCancellationRequested){
                        report("连接或授权未通过，请检查手机配对、票据和文件后重试。");
                        await Task.Delay(300,Token);
                    }
                }
            }catch(Exception) when(Token.IsCancellationRequested){}
            catch{Stop();throw;}
        }
        private async Task Handle(Socket socket,X509Certificate2 cert){
            using var initial=CancellationTokenSource.CreateLinkedTokenSource(Token);
            initial.CancelAfter(TimeSpan.FromSeconds(12));
            var pinning=await Inspect(initial.Token);
            using var network=new NetworkStream(socket);
            using var tls=new SslStream(network,false);
            await tls.AuthenticateAsServerAsync(new SslServerAuthenticationOptions{
                ServerCertificate=cert,ClientCertificateRequired=true,AllowRenegotiation=false,AllowTlsResume=false,
                EnabledSslProtocols=SslProtocols.Tls12|SslProtocols.Tls13,
                CertificateRevocationCheckMode=X509RevocationMode.NoCheck,
                // Exact per-session WD leaf pin for the phone's self-signed AndroidKeyStore key.
                // Only tolerate the missing public root. Reject time, policy and signature errors.
                RemoteCertificateValidationCallback=(_,leaf,chain,errors)=>
                    leaf is X509Certificate2 phone && chain!=null &&
                    (errors==SslPolicyErrors.None || errors==SslPolicyErrors.RemoteCertificateChainErrors) &&
                    chain.ChainStatus.All(s=>s.Status is X509ChainStatusFlags.UntrustedRoot or X509ChainStatusFlags.NoError) &&
                    phone.GetCertHashString(HashAlgorithmName.SHA256)==pinning.Certificate
            },initial.Token);
            if(PairDigest(tls)!=pinning.Binding || tls.LocalCertificate?.GetCertHashString(HashAlgorithmName.SHA256)!=pin)
                throw new UnauthorizedAccessException();
            var header=new byte[70];
            await tls.ReadExactlyAsync(header,initial.Token);
            if(header[69]!=10 || header.Any(b=>b>127) || await Inspect(initial.Token)!=pinning)
                throw new InvalidDataException();
            var action=Encoding.ASCII.GetString(header,0,5);
            var id=Encoding.ASCII.GetString(header,5,64);
            if(action=="PAIR " && !pinning.Active && id==pinning.Nonce){
                using var deadline=CancellationTokenSource.CreateLinkedTokenSource(Token);
                deadline.CancelAfter(TimeSpan.FromSeconds(90));
                await confirm(id,tls,deadline.Token);
                if(await Inspect(deadline.Token)!=(pinning with {Active=true}))throw new UnauthorizedAccessException();
                await tls.WriteAsync("OK\n"u8.ToArray(),deadline.Token);
                report("配对已确认。每次收发仍需在直传申请中单独允许。");
                return;
            }
            if(action!="FILE " || !pinning.Active)throw new UnauthorizedAccessException();
            using var lease=new PipeLease(owner,id,tls);
            var ticket=lease.Revalidate();
            if(ticket.GetProperty("device").GetString()!=Device)throw new UnauthorizedAccessException();
            var intent=ticket.GetProperty("intent");
            if(intent.GetProperty("upload").GetBoolean()){
                var inbox=DirectSelection.PrivateDirectory("Inbox");
                var permit=Session.BindIncoming(lease,tls,id);
                await tls.WriteAsync("OK\n"u8.ToArray(),initial.Token);
                var path=Wire.Receive(tls,permit,inbox,Token);
                report("接收完成，已验证 SHA-256。\n"+path);
            }else{
                DirectSelection source;
                await mutations.WaitAsync(initial.Token);
                try{
                    source=selection??throw new UnauthorizedAccessException();
                    source.Retain();
                }finally{mutations.Release();}
                try{
                    var permit=Session.Bind(lease,tls,id,source.Manifest,true);
                    await tls.WriteAsync("OK\n"u8.ToArray(),initial.Token);
                    Wire.SendSelected(tls,permit,source,Token);
                    report("手机已确认收到文件。");
                }finally{source.Dispose();}
            }
        }
    }
}
