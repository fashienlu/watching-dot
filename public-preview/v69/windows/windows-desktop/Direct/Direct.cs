using System;
using System.IO;
using System.Linq;
using System.Collections.Generic;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Net.Security;
using System.Security.Cryptography;
using System.Buffers.Binary;

namespace WatchingDot.Direct;

// Host-issued capabilities, never constructed from discovery or a transfer frame.
// Allows must check the current WD pairing, peer binding, expiry, revocation,
// direction and independently approved manifest on every call.
public sealed record Permit(string Device, string PeerCertSha256, string ManifestSha256,
                            bool Send, Func<Permit,bool> Allows, long? ApprovedBytes=null, int? ApprovedCount=null);
public sealed record Item(string Path, long Size, string Hash, bool Directory);
public sealed record Offer(int Version, Item[] Items) {
    public string Digest => Convert.ToHexString(SHA256.HashData(JsonSerializer.SerializeToUtf8Bytes(Items)));
}
public static class Direct {
    const int Block = 256*1024, MaxItems=4096, MaxMeta=1024*1024;
    const long MaxBytes=64L<<30;
    static readonly SemaphoreSlim Slots=new(2,2);
    static int queued;
    public static int Pending => Volatile.Read(ref queued);
    static void Require(bool value, [System.Runtime.CompilerServices.CallerLineNumber] int line=0) { if(!value) throw new InvalidDataException("Invalid WD transfer at "+line); }
    static void Check(SslStream tls, Permit grant, bool sending, CancellationToken stop) {
        stop.ThrowIfCancellationRequested();
        if(!tls.IsAuthenticated || !tls.IsEncrypted || !tls.IsMutuallyAuthenticated ||
           tls.RemoteCertificate==null || tls.RemoteCertificate.GetCertHashString(HashAlgorithmName.SHA256)!=grant.PeerCertSha256 ||
           string.IsNullOrWhiteSpace(grant.Device) || grant.Send!=sending || !grant.Allows(grant))
            throw new UnauthorizedAccessException("WD transfer not authorized");
    }
    static void NoLink(string path) {
        Require((File.GetAttributes(path)&FileAttributes.ReparsePoint)==0);
    }
    internal static void Safe(string rel) {
        Require(!string.IsNullOrWhiteSpace(rel) && rel.Length<=512 && rel.IsNormalized());
        var bits=rel.Split('/');
        Require(bits.Length<=24);
        foreach(var s in bits) {
            Require(s.Length>0 && s.Length<=180 && s.Trim()==s && !s.EndsWith('.') &&
                !s.Any(c=>char.IsControl(c)||"\\:*?\"<>|".Contains(c)||c is >= '\u202a' and <= '\u202e' or >= '\u2066' and <= '\u2069'));
            var stem=s.Split('.')[0].TrimEnd().ToUpperInvariant();
            Require(stem is not ("CON" or "NUL" or "PRN" or "AUX" or "CONIN$" or "CONOUT$") &&
                !(stem.Length==4 && (stem.StartsWith("COM")||stem.StartsWith("LPT")) && "0123456789¹²³".Contains(stem[3])));
        }
    }
    public static long Validate(Offer offer) {
        Require(offer.Version==1 && offer.Items is {Length:>0 and <=MaxItems});
        long total=0;
        var seen=new Dictionary<string,bool>(StringComparer.OrdinalIgnoreCase);
        foreach(var f in offer.Items) {
            Safe(f.Path);
            int cut=f.Path.LastIndexOf('/');
            Require(cut<0 || (seen.TryGetValue(f.Path[..cut],out var dir)&&dir));
            Require(seen.TryAdd(f.Path,f.Directory) && f.Size>=0 && f.Size<=MaxBytes-total);
            Require(f.Directory ? f.Hash==""&&f.Size==0 : f.Hash.Length==64&&f.Hash.All(Uri.IsHexDigit));
            total+=f.Size;
        }
        return total;
    }
    static string Hash(Stream s) => Convert.ToHexString(SHA256.HashData(s));
    public static Offer Inspect(string source) {
        var list=new List<Item>();
        long bytes=0;
        void Add(string p,string rel) {
            NoLink(p); Safe(rel); Require(list.Count<MaxItems);
            if(Directory.Exists(p)) {
                list.Add(new(rel,0,"",true));
                foreach(var entry in Directory.EnumerateFileSystemEntries(p).Take(MaxItems+1).OrderBy(x=>x,StringComparer.Ordinal))
                    Add(entry,rel+"/"+Path.GetFileName(entry));
            } else {
                using var file=File.OpenRead(p);
                Require(file.Length<=MaxBytes-bytes); bytes+=file.Length;
                list.Add(new(rel,file.Length,Hash(file),false));
            }
        }
        source=Path.TrimEndingDirectorySeparator(Path.GetFullPath(source));
        Add(source,Path.GetFileName(source));
        var offer=new Offer(1,list.ToArray()); Validate(offer); return offer;
    }
    static void Number(Stream s,long n) {
        Span<byte> b=stackalloc byte[8]; BinaryPrimitives.WriteInt64BigEndian(b,n); s.Write(b);
    }
    static long ReadNumber(Stream s) {
        Span<byte> b=stackalloc byte[8]; s.ReadExactly(b); return BinaryPrimitives.ReadInt64BigEndian(b);
    }
    // Each TLS session serves exactly one job. Host owns session disposal.
    static T Run<T>(SslStream s,Permit grant,bool sending,CancellationToken stop,Func<Action,T> body) {
        if(Interlocked.Increment(ref queued)>16){Interlocked.Decrement(ref queued);throw new IOException("Transfer queue full");}
        try {
            Check(s,grant,sending,stop);
            if(!Slots.Wait(TimeSpan.FromSeconds(10),stop))throw new TimeoutException();
            try {
                s.ReadTimeout=s.WriteTimeout=15000;
                Action guard=()=>Check(s,grant,sending,stop);
                guard(); return body(guard);
            }finally{Slots.Release();}
        }finally{Interlocked.Decrement(ref queued);}
    }
    internal static long SendSelected(SslStream s,Permit grant,DirectSelection source,CancellationToken stop) =>
        SendCore(s,grant,source.Path,source.Manifest,source,stop);
    public static long Send(SslStream s,Permit grant,string source,Offer offer,CancellationToken stop=default) =>
        SendCore(s,grant,source,offer,null,stop);
    private static long SendCore(SslStream s,Permit grant,string source,Offer offer,DirectSelection? selected,CancellationToken stop) =>
        Run(s,grant,true,stop,guard=>{
            var frozen=new Offer(offer.Version,offer.Items.ToArray());
            Validate(frozen); Require(frozen.Digest==grant.ManifestSha256);
            var bytes=JsonSerializer.SerializeToUtf8Bytes(frozen);
            Require(bytes.Length<=MaxMeta); Number(s,bytes.Length); s.Write(bytes);
            string root=Path.TrimEndingDirectorySeparator(Path.GetFullPath(source));
            var buf=new byte[Block]; long sent=0;
            foreach(var f in frozen.Items) {
                guard();
                var parts=f.Path.Split('/');
                Require(parts[0]==Path.GetFileName(root));
                var path=root;NoLink(path);
                foreach(var part in parts.Skip(1)){path=Path.Combine(path,part);NoLink(path);}
                if(f.Directory)continue;
                using var file=selected==null?File.OpenRead(path):null;
                long offset=ReadNumber(s);
                Require((file==null || file.Length==f.Size) && offset>=0 && offset<=f.Size);
                if(file!=null)file.Position=offset;
                while(offset<f.Size) {
                    guard();
                    int count=(int)Math.Min(Block,f.Size-offset);
                    int n=selected==null?file!.Read(buf,0,count):selected.ReadBlock(buf.AsSpan(0,count),offset);
                    Require(n>0); s.Write(buf,0,n); sent+=n;offset+=n;
                }
            }
            guard(); Require(ReadNumber(s)==1); return sent;
        });
    // inbox is a pre-created, private WD-owned local directory, never supplied by the sender.
    public static string Receive(SslStream s,Permit grant,string inbox,CancellationToken stop=default) =>
        Run(s,grant,false,stop,guard=>{
            long size=ReadNumber(s);Require(size>0 && size<=MaxMeta);
            var bytes=new byte[(int)size];s.ReadExactly(bytes);
            var offer=JsonSerializer.Deserialize<Offer>(bytes)??throw new InvalidDataException();
            long total=Validate(offer);
            Require(offer.Digest==grant.ManifestSha256);
            Require(grant.ApprovedBytes==null || grant.ApprovedBytes==total);
            Require(grant.ApprovedCount==null || grant.ApprovedCount==offer.Items.Length);
            inbox=Path.GetFullPath(inbox); NoLink(inbox);
            string id=Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(grant.Device+"\0"+offer.Digest)));
            string dest=Path.Combine(inbox,id), tmp=dest+".part";
            using var lease=new FileStream(dest+".lock",FileMode.CreateNew,FileAccess.Write,FileShare.None,1,FileOptions.DeleteOnClose);
            bool committed=Directory.Exists(dest);
            string stage=committed?dest:tmp;
            if(!committed)Directory.CreateDirectory(stage);
            NoLink(stage);
            var buf=new byte[Block]; long available=new DriveInfo(Path.GetPathRoot(inbox)).AvailableFreeSpace;
            foreach(var f in offer.Items) {
                guard(); string p=Path.Combine(stage,f.Path);
                if(f.Directory){if(!committed)Directory.CreateDirectory(p);NoLink(p);continue;}
                if(File.Exists(p))NoLink(p);
                using var file=new FileStream(p,committed?FileMode.Open:FileMode.OpenOrCreate,
                    committed?FileAccess.Read:FileAccess.ReadWrite,FileShare.None);
                long offset=file.Length;
                Require(offset<=f.Size && (!committed || offset==f.Size));
                available-=f.Size-offset;
                Require(available>=(OperatingSystem.IsWindows() && Path.GetPathRoot(inbox).Equals(@"C:\",StringComparison.OrdinalIgnoreCase)?5L<<30:128L<<20));
                Number(s,offset);file.Position=offset;
                while(file.Position<f.Size) {
                    guard();int n=s.Read(buf,0,(int)Math.Min(Block,f.Size-file.Position));
                    Require(n>0);file.Write(buf,0,n);
                }
                if(!committed)file.Flush(true);
                file.Position=0;
                if(Hash(file)!=f.Hash) {
                    if(!committed)file.SetLength(0);
                    throw new InvalidDataException("Digest mismatch");
                }
            }
            guard(); if(!committed)Directory.Move(tmp,dest);
            Number(s,1);return dest;
        });
}
