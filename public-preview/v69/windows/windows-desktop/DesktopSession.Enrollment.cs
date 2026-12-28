using System;
using System.Linq;
using System.Net.Security;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace WatchingDot;
internal sealed partial class DesktopSession {
    private static string PairDigest(SslStream tls) {
        if(!tls.IsServer || !tls.IsAuthenticated || !tls.IsEncrypted || !tls.IsMutuallyAuthenticated ||
           tls.RemoteCertificate is not X509Certificate2 phone || tls.LocalCertificate is not X509Certificate2 big)
            throw new UnauthorizedAccessException();
        static string Parts(X509Certificate2 c) {
            if(c.NotAfter.ToUniversalTime()<=DateTime.UtcNow || c.NotBefore.ToUniversalTime()>DateTime.UtcNow)
                throw new UnauthorizedAccessException();
            return c.GetCertHashString(HashAlgorithmName.SHA256)+
                Convert.ToHexString(SHA256.HashData(c.PublicKey.ExportSubjectPublicKeyInfo()));
        }
        return Convert.ToHexString(SHA256.HashData(Encoding.ASCII.GetBytes("WD-PAIR-1:"+Parts(phone)+Parts(big))));
    }
    // The owner must select an existing WD device independently of the incoming peer.
    // Invoke only on a validated mTLS channel. The confirmation UI compares with the paired phone.
    internal async Task ConfirmEnrollmentAsync(string selectedDevice,string nonce,SslStream tls,
        Microsoft.UI.Xaml.XamlRoot root,CancellationToken ct) {
        var binding=PairDigest(tls);
        var child=owned??throw new UnauthorizedAccessException();
        if(ToolsReader is not {IsDirectFixture:true} reader || root is null ||
           !(await reader.PairedDevicesAsync(ct)).Any(x=>x.Id==selectedDevice) ||
           child!=owned || reader!=ToolsReader)throw new UnauthorizedAccessException();
        ct.ThrowIfCancellationRequested();
        var dialog=new Microsoft.UI.Xaml.Controls.ContentDialog{
            XamlRoot=root,Title="核对直传设备",PrimaryButtonText="一致，允许绑定",CloseButtonText="取消",
            DefaultButton=Microsoft.UI.Xaml.Controls.ContentDialogButton.Close,
            Content=new Microsoft.UI.Xaml.Controls.TextBlock{TextWrapping=Microsoft.UI.Xaml.TextWrapping.Wrap,
                Text=$"请逐项核对手机显示的设备、指纹和申请编号。\n{selectedDevice}\n{binding}\n申请 {nonce}"}
        };
        var dispatcher=dialog.DispatcherQueue;
        using var dismiss=ct.Register(()=>dispatcher.TryEnqueue(()=>dialog.Hide()));
        if(await dialog.ShowAsync()!=Microsoft.UI.Xaml.Controls.ContentDialogResult.Primary ||
           reader!=ToolsReader || binding!=PairDigest(tls) || child!=owned)
            throw new UnauthorizedAccessException();
        await RegistrationAsync(selectedDevice,nonce,binding,true,ct);
    }
    internal Task RevokeEnrollmentAsync(string device,string nonce,string binding,CancellationToken ct) =>
        RegistrationAsync(device,nonce,binding,false,ct);
    private async Task RegistrationAsync(string device,string id,string pin,bool enable,CancellationToken ct) {
        if(!Regex.IsMatch(device,@"\A[a-f0-9]{32}\z") ||
           !Regex.IsMatch(id,@"\A[a-f0-9]{64}\z") || !Regex.IsMatch(pin,@"\A[A-F0-9]{64}\z"))
            throw new UnauthorizedAccessException();
        var child=owned??throw new UnauthorizedAccessException();
        await gate.WaitAsync(ct);
        try{
            ct.ThrowIfCancellationRequested();
            if(disposed || child!=owned || child.HasExited || ToolsReader?.IsDirectFixture!=true)throw new UnauthorizedAccessException();
            var seq=Guid.NewGuid().ToString("N");
            var action=enable?"bind":"revoke";
            var reply=await ExchangeAsync(new {op="direct-lease",job=new {seq,id,device,pin,action}});
            if(!reply.Ok || reply.BackendPid<=0 || reply.Ack is not System.Text.Json.JsonElement ack ||
               ack.GetProperty("seq").GetString()!=seq || !ack.GetProperty("ok").GetBoolean())
                throw new UnauthorizedAccessException();
        }finally{gate.Release();}
    }
}
