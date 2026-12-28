using System;
using System.Security.Cryptography;
using System.Net.Security;
using System.Text.Json;
namespace WatchingDot.Direct;

// The desktop host obtains these callbacks from its trusted WD IPC session.
// Never implement them using the peer's socket, a browser reply or a cached approval.
public interface ILocalLease : IDisposable {
    JsonElement Revalidate();
}
public static class Session {
    // Incoming peer certificate has already passed normal TLS validation.
    // The host, not the peer, selects the approved ticket and output directory.
    public static string Receive(ILocalLease lease,SslStream stream,string selectedId,string inbox,System.Threading.CancellationToken stop) =>
        Direct.Receive(stream,BindIncoming(lease,stream,selectedId),inbox,stop);
    internal static Permit BindIncoming(ILocalLease lease,SslStream stream,string selectedId) {
        if(!stream.IsAuthenticated || !stream.IsMutuallyAuthenticated || !stream.IsEncrypted || stream.RemoteCertificate==null)
            throw new UnauthorizedAccessException();
        string pin=stream.RemoteCertificate.GetCertHashString(HashAlgorithmName.SHA256);
        var intent=lease.Revalidate().GetProperty("intent");
        return Create(lease,selectedId,pin,intent.GetProperty("manifest").GetString()!,false,
                         intent.GetProperty("bytes").GetInt64(),intent.GetProperty("entries").GetInt32());
    }
    public static Permit Bind(ILocalLease lease, SslStream stream, string selectedId, Offer expected, bool sending) {
        if(!stream.IsAuthenticated || !stream.IsMutuallyAuthenticated || !stream.IsEncrypted || stream.RemoteCertificate==null)
            throw new UnauthorizedAccessException();
        string pin=stream.RemoteCertificate.GetCertHashString(HashAlgorithmName.SHA256);
        return BindVerified(lease,selectedId,pin,expected,sending);
    }
    internal static Permit BindVerified(ILocalLease lease,string id,string pin,Offer offer,bool sending){
        var size=Direct.Validate(offer);
        var digest=offer.Digest;
        var entries=offer.Items.Length;
        return Create(lease,id,pin,digest,sending,size,entries);
    }
    private static Permit Create(ILocalLease lease,string id,string pin,string digest,bool sending,long size,int entries){
        var first=lease.Revalidate();
        var device=first.GetProperty("device").GetString();
        bool Check(JsonElement ticket) {
            var intent=ticket.GetProperty("intent");
            return !string.IsNullOrWhiteSpace(device) && ticket.GetProperty("device").GetString()==device &&
                ticket.GetProperty("id").GetString()==id && ticket.GetProperty("approved").GetBoolean() &&
                ticket.GetProperty("expires").GetInt64()>DateTimeOffset.UtcNow.ToUnixTimeSeconds() &&
                intent.GetProperty("upload").GetBoolean()!=sending &&
                intent.GetProperty("certificate").GetString()==pin &&
                intent.GetProperty("manifest").GetString()==digest &&
                intent.GetProperty("entries").GetInt32()==entries &&
                intent.GetProperty("bytes").GetInt64()==size;
        }
        if(!Check(first))throw new UnauthorizedAccessException();
        return new Permit(device,pin,digest,sending,p=>p.Device==device && p.Send==sending &&
            p.PeerCertSha256==pin && p.ManifestSha256==digest && p.ApprovedBytes==size && p.ApprovedCount==entries && Check(lease.Revalidate()),size,entries);
    }
}
