using System;
using System.Net;
using System.Net.Sockets;
using System.Threading;
using System.Threading.Tasks;

namespace WatchingDot.Direct;

public static partial class Lan {
    // The host supplies an explicitly enabled interface and current pairing.
    // Leave if the OS already owns 5353. No reuse, firewall exceptions or alternate ports.
    public static async Task Respond(Guid alias,IPAddress nic,Func<IPAddress,bool> trusted,CancellationToken stop) {
        Check(Local(nic) && alias!=Guid.Empty);
        stop.ThrowIfCancellationRequested();
        using var udp=new UdpClient(AddressFamily.InterNetwork);
        udp.ExclusiveAddressUse=true;
        udp.Client.Bind(new IPEndPoint(nic,5353));
        udp.JoinMulticastGroup(IPAddress.Parse("224.0.0.251"),nic);
        udp.Ttl=255;
        while(!stop.IsCancellationRequested) {
            var packet=await udp.ReceiveAsync(stop).ConfigureAwait(false);
            var peer=packet.RemoteEndPoint;
            if(!Local(peer.Address)||peer.Address.Equals(nic)||peer.Port<=1023||peer.Port==5353)continue;
            if(await Reply(udp,packet,alias,nic,trusted,stop).ConfigureAwait(false))
                await Task.Delay(250,stop).ConfigureAwait(false);
        }
    }
    internal static async Task<bool> Reply(UdpClient udp,UdpReceiveResult r,Guid alias,IPAddress nic,Func<IPAddress,bool> trusted,CancellationToken stop) {
        if(r.Buffer.Length!=59 || !trusted(r.RemoteEndPoint.Address))return false;
        byte[] response;
        try{response=Answer(r.Buffer,alias,nic);}catch(System.IO.InvalidDataException){return false;}
        await udp.SendAsync(response,r.RemoteEndPoint,stop).ConfigureAwait(false);
        return true;
    }
}