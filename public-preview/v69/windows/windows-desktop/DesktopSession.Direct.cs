using System;
using System.IO;
using System.Net.Security;
using System.Security.Cryptography;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using WatchingDot.Direct;

namespace WatchingDot;
internal sealed partial class DesktopSession
{
    // Called only by a background worker after WD pairing and normal mTLS.
    // Do not call SendAsync: it is allowed to start another host on failure.
    private sealed class PipeLease : ILocalLease
    {
        private readonly DesktopSession owner;
        private readonly System.Diagnostics.Process child;
        private readonly string id;
        private int backend,closed;
        internal PipeLease(DesktopSession owner,string id,SslStream tls){
            if(!tls.IsAuthenticated || !tls.IsEncrypted || !tls.IsMutuallyAuthenticated ||
               tls.RemoteCertificate is null || id.Length!=64 || !System.Text.RegularExpressions.Regex.IsMatch(id,@"\A[a-f0-9]{64}\z"))
                throw new UnauthorizedAccessException();
            this.owner=owner; this.id=id;
            child=owner.owned??throw new IOException("No managed host");
            Exchange("claim",tls.RemoteCertificate.GetCertHashString(HashAlgorithmName.SHA256),PairDigest(tls));
        }
        private JsonElement Exchange(string action,string pin,string binding=""){
            if(!owner.gate.Wait(3000))throw new TimeoutException();
            try{
                if(owner.disposed || !ReferenceEquals(owner.owned,child)||child.HasExited)throw new IOException();
                var seq=Guid.NewGuid().ToString("N");
                var response=owner.ExchangeAsync(new {op="direct-lease",job=new {seq,id,action,pin,binding}}).GetAwaiter().GetResult();
                if(!response.Ok || response.BackendPid<=0 || (backend!=0 && backend!=response.BackendPid) ||
                   response.Ack is not JsonElement ack || ack.GetProperty("seq").GetString()!=seq ||
                   !ack.GetProperty("ok").GetBoolean())throw new UnauthorizedAccessException();
                backend=response.BackendPid;
                var ticket=ack.GetProperty("ticket");
                if(action!="release" && ticket.GetProperty("id").GetString()!=id)throw new UnauthorizedAccessException();
                return ticket.Clone();
            }finally{owner.gate.Release();}
        }
        public JsonElement Revalidate(){
            ObjectDisposedException.ThrowIf(Volatile.Read(ref closed)!=0,this);
            return Exchange("check","");
        }
        public void Dispose(){
            if(Interlocked.Exchange(ref closed,1)!=0)return;
            try{Exchange("release","");}catch(Exception){/* backend holds the bounded expiry timer */}
        }
    }
    private volatile DirectHost? directHost;
}
