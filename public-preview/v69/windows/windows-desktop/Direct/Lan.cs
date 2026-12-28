using System;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Threading;
using System.Text;
using System.Buffers.Binary;
using System.Security.Cryptography;
using System.Threading.Tasks;

namespace WatchingDot.Direct;

// Private per-pair random alias. The trusted port and permitted routes come
// from WD pairing, never from a packet. No machine/account name in multicast.
public static partial class Lan {
    static void Check(bool value) {if(!value)throw new InvalidDataException("Invalid mDNS answer");}
    static bool Local(IPAddress a) {
        var b=a.GetAddressBytes();
        return b.Length==4 && (b[0]==10 || b[0]==172 && b[1]>=16 && b[1]<=31 || b[0]==192&&b[1]==168);
    }
    static bool Tail(IPAddress a) {
        var b=a.GetAddressBytes();return b.Length==4 && b[0]==100 && b[1]>=64 && b[1]<=127;
    }
    public static byte[] Query(Guid alias, ushort id) {
        Check(alias!=Guid.Empty && id!=0);
        var name=Encoding.ASCII.GetBytes("wd-"+alias.ToString("N"));
        var q=new byte[12+1+name.Length+7+4];
        BinaryPrimitives.WriteUInt16BigEndian(q,id);q[5]=1;q[12]=(byte)name.Length;
        name.CopyTo(q,13);new byte[]{5,108,111,99,97,108,0,0,1,0,1}.CopyTo(q,13+name.Length);
        return q;
    }
    // Legacy unicast responses to a query from an ephemeral UDP source port.
    public static byte[] Answer(byte[] q, Guid alias, IPAddress local) {
        Check(Local(local) && q.Length>=12 && q.AsSpan().SequenceEqual(Query(alias,BinaryPrimitives.ReadUInt16BigEndian(q))));
        var a=new byte[q.Length+16];q.CopyTo(a,0);a[2]=0x84;a[7]=1;
        new byte[]{192,12,0,1,0,1,0,0,0,10,0,4}.CopyTo(a,q.Length);
        local.GetAddressBytes().CopyTo(a,q.Length+12);return a;
    }
    static ushort Word(byte[] a,int i) {
        Check(i>=0 && i<=a.Length-2);return BinaryPrimitives.ReadUInt16BigEndian(a.AsSpan(i));
    }
    public static IPAddress Parse(byte[] packet,byte[] query,IPEndPoint source) {
        int pos=query.Length;
        Check(source.Port==5353 && Local(source.Address) && packet.Length>=pos+16 && packet.Length<=1500 &&
              Word(packet,0)==Word(query,0) && Word(packet,2)==0x8400 && Word(packet,4)==1 &&
              Word(packet,6)==1 && Word(packet,8)==0 && Word(packet,10)==0 &&
              packet.AsSpan(12,pos-12).SequenceEqual(query.AsSpan(12)));
        if(Word(packet,pos)==0xc00c)pos+=2;
        else {
            Check(packet.Length>=pos+query.Length-16 && packet.AsSpan(pos,query.Length-16).SequenceEqual(query.AsSpan(12,query.Length-16)));
            pos+=query.Length-16;
        }
        Check(packet.Length==pos+14 && Word(packet,pos)==1 && Word(packet,pos+2)==1 &&
              BinaryPrimitives.ReadUInt32BigEndian(packet.AsSpan(pos+4)) is >0 and <=10 &&
              Word(packet,pos+8)==4 && source.Address.Equals(new IPAddress(packet.AsSpan(pos+10))));
        return source.Address;
    }
    public static async Task<IPAddress> Discover(Guid alias,IPAddress nic,Func<IPAddress,bool> pairedRoute,CancellationToken cancel) {
        Check(Local(nic));
        using var timeout=CancellationTokenSource.CreateLinkedTokenSource(cancel);
        timeout.CancelAfter(1200);
        using var udp=new UdpClient(new IPEndPoint(nic,0));
        udp.Client.SetSocketOption(SocketOptionLevel.IP,SocketOptionName.MulticastInterface,nic.GetAddressBytes());
        udp.Client.SetSocketOption(SocketOptionLevel.IP,SocketOptionName.MulticastTimeToLive,255);
        var query=Query(alias,(ushort)RandomNumberGenerator.GetInt32(1,65536));
        await udp.SendAsync(query,new IPEndPoint(IPAddress.Parse("224.0.0.251"),5353),timeout.Token);
        try {
            for(int i=0;i<16;i++) {
                var r=await udp.ReceiveAsync(timeout.Token);
                IPAddress ip;
                try{ip=Parse(r.Buffer,query,r.RemoteEndPoint);}catch(InvalidDataException){continue;}
                if(pairedRoute(ip))return ip;
            }
        }catch(OperationCanceledException) when (!cancel.IsCancellationRequested){}
        return null;
    }
    // Connect delegates must perform normal TLS and WD authentication.
    // Never retry a certificate, pairing or authorization rejection on another route.
    public static async Task<T> Connect<T>(IPAddress local, IPAddress tail, Func<IPAddress,bool> approved,
                                          Func<IPAddress,CancellationToken,Task<T>> connect, CancellationToken ct) {
        ct.ThrowIfCancellationRequested();
        if(local!=null && Local(local) && approved(local)) {
            try {return await connect(local,ct);}
            catch(SocketException e) when(e.SocketErrorCode is SocketError.TimedOut or SocketError.HostUnreachable
                or SocketError.NetworkUnreachable or SocketError.ConnectionRefused){}
            catch(TimeoutException){}
        }
        ct.ThrowIfCancellationRequested();
        if(tail==null || !Tail(tail) || !approved(tail))throw new UnauthorizedAccessException();
        return await connect(tail,ct);
    }
}