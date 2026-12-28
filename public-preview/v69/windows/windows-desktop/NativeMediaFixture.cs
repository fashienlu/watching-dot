using System;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Media.Core;
using Windows.Media.Playback;
using System.Collections.Generic;

namespace WatchingDot;
internal static class NativeMediaFixture {
    internal static async Task<(bool Archive,bool Hls,int Requests)> Run(StackPanel area,string folder){
        var media=new MediaPlayerElement{Width=320,Height=180,AreTransportControlsEnabled=true,HorizontalAlignment=HorizontalAlignment.Left};
        area.Children.Add(media);
        async Task Decode(MediaSource src){
            using var player=new MediaPlayer{AutoPlay=false,Source=src,IsMuted=true};
            var opened=new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            player.MediaOpened+=(_,_)=>opened.TrySetResult(true);
            player.MediaFailed+=(_,args)=>opened.TrySetException(new IOException("MediaFailed "+args.Error+" "+args.ExtendedErrorCode));
            media.SetMediaPlayer(player);
            try{player.Play();await opened.Task.WaitAsync(TimeSpan.FromSeconds(12));
            for(var i=0;i<60;i++){if(player.PlaybackSession.Position.TotalMilliseconds>150&&player.PlaybackSession.NaturalVideoWidth==320)return;await Task.Delay(100);}
            throw new IOException("No native playback progress");}finally{player.Pause();media.SetMediaPlayer(null);player.Source=null;}
        }
        try{
            using var scope=new CancellationTokenSource(TimeSpan.FromSeconds(30));
            var bytes=File.ReadAllBytes(Path.Combine(folder,"clip.mp4"));int reads=0;
            using(var stream=new NativeArchiveStream(bytes.Length,(pos,n,ct)=>{ct.ThrowIfCancellationRequested();reads++;return Task.FromResult(bytes.AsSpan((int)pos,n).ToArray());},scope.Token))
            using(var random=stream.AsRandomAccessStream())
            using(var src=MediaSource.CreateFromStream(random,"video/mp4"))await Decode(src);
            if(reads==0)throw new IOException("Native archive not read");
            var origin=new Uri("https://127.0.0.1:29447/");
            var start=new Uri(origin,NativeMediaContract.Camera+"index.m3u8");
            int requests=0;
            Task<(Uri Target,byte[] Bytes,string Mime)> Get(Uri uri,CancellationToken ct){
                ct.ThrowIfCancellationRequested();NativeMediaContract.Authorize(origin,uri);
                if(!uri.AbsolutePath.StartsWith(NativeMediaContract.Camera,StringComparison.Ordinal))throw new InvalidDataException();
                var f=uri.AbsolutePath[NativeMediaContract.Camera.Length..];if(f is not ("index.m3u8" or "init.mp4" or "seg0.m4s" or "seg1.m4s" or "seg2.m4s" or "seg3.m4s"))throw new InvalidDataException();
                Interlocked.Increment(ref requests);return Task.FromResult((uri,File.ReadAllBytes(Path.Combine(folder,f)),f.EndsWith(".m3u8")?"application/vnd.apple.mpegurl":f.EndsWith(".m4s")?"video/iso.segment":"video/mp4"));
            }
            using(var hls=await NativeHlsPlayer.OpenFrom(await Get(start,scope.Token),Get,scope.Token))await Decode(hls.Source);
            if(requests<3)throw new IOException("HLS filter not used for media");
            return (true,true,requests);
        }finally{area.Children.Remove(media);}
    }
}

