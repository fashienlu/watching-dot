using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security.Cryptography;
using System.Threading;
using IOPath=System.IO.Path;

namespace WatchingDot.Direct;

// The only source of a download is a local owner selection. Keep a read lock
// until the corresponding offer and any already-started send have ended.
internal sealed class DirectSelection : IDisposable
{
    private readonly FileStream locked;
    private readonly bool temporary;
    private int references=1;
    internal string Path=>locked.Name;
    internal int ReadBlock(Span<byte> block,long offset)=>RandomAccess.Read(locked.SafeFileHandle,block,offset);
    internal Offer Manifest {get;}
    internal object Metadata {get;}
    private DirectSelection(string path,bool temporary,CancellationToken ct){
        this.temporary=temporary;
        locked=File.OpenRead(path);
        try{
            var name=IOPath.GetFileName(path);
            Direct.Safe(name);
            var bytes=locked.Length;
            if(bytes>64L<<30)throw new IOException();
            using var digest=IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
            var block=new byte[256*1024];
            int n;
            while((n=locked.Read(block))!=0){
                ct.ThrowIfCancellationRequested();
                digest.AppendData(block,0,n);
            }
            var sha256=Convert.ToHexString(digest.GetHashAndReset());
            Manifest=new Offer(1,new[]{new Item(name,bytes,sha256,false)});
            Metadata=new {name,bytes,sha256,manifest=Manifest.Digest};
        }catch{locked.Dispose();throw;}
    }
    internal void Retain()=>Interlocked.Increment(ref references);
    public void Dispose(){
        if(Interlocked.Decrement(ref references)!=0)return;
        string name=Path;
        locked.Dispose();
        if(temporary)File.Delete(name);
    }
    private static void CheckLocal(string path){
        if(!IOPath.IsPathFullyQualified(path) || path.StartsWith(@"\\",StringComparison.Ordinal) ||
           path.IndexOf(':',2)>=0 || new DriveInfo(IOPath.GetPathRoot(path)!).DriveType!=DriveType.Fixed)
            throw new IOException();
        for(string? p=path;p!=null;p=IOPath.GetDirectoryName(p))
            if((File.GetAttributes(p)&FileAttributes.ReparsePoint)!=0)throw new IOException();
    }
    internal static string PrivateDirectory(string child){
        var path=Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        CheckLocal(path);
        foreach(var segment in new[]{"WatchingDotPublic","DirectFixture",child}){
            path=IOPath.Combine(path,segment);
            Directory.CreateDirectory(path);
            CheckLocal(path);
        }
        return path;
    }
    internal static DirectSelection Prepare(string[] files,CancellationToken ct){
        if(files.Length is 0 or >4096)throw new IOException();
        foreach(var path in files)CheckLocal(path);
        if(files.Length==1 && File.Exists(files[0]))return new(files[0],false,ct);
        var directory=PrivateDirectory("Outgoing");
        var volume=new DriveInfo(IOPath.GetPathRoot(directory)!);
        var archive=IOPath.Combine(directory,"WD-"+Guid.NewGuid().ToString("N")+".zip");
        var created=false;
        try{
            using(var output=new FileStream(archive,FileMode.CreateNew,FileAccess.Write,FileShare.None)){
                created=true;
                using var zip=new ZipArchive(output,ZipArchiveMode.Create);
                var names=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                long total=0;
                var buffer=new byte[256*1024];
                void Add(string path,string relative){
                    ct.ThrowIfCancellationRequested();
                    CheckLocal(path);
                    Direct.Safe(relative);
                    if(!names.Add(relative) || names.Count>4096 || path.Equals(archive,StringComparison.OrdinalIgnoreCase))
                        throw new IOException();
                    if(Directory.Exists(path)){
                        zip.CreateEntry(relative+"/");
                        foreach(var file in Directory.EnumerateFileSystemEntries(path))
                            Add(file,relative+"/"+IOPath.GetFileName(file));
                        return;
                    }
                    using var input=File.OpenRead(path);
                    if(input.Length>(64L<<30)-total || volume.AvailableFreeSpace-input.Length<(5L<<30)+(8L<<20))
                        throw new IOException();
                    total+=input.Length;
                    using var target=zip.CreateEntry(relative,CompressionLevel.NoCompression).Open();
                    int n;
                    while((n=input.Read(buffer))!=0){ct.ThrowIfCancellationRequested();target.Write(buffer,0,n);}
                }
                foreach(var file in files)Add(file,IOPath.GetFileName(file));
            }
            return new DirectSelection(archive,true,ct);
        }catch{if(created)File.Delete(archive);throw;}
    }
}
