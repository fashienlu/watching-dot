package dev.watchingdot.wd_android

import androidx.annotation.OptIn
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.ui.PlayerView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

internal data class WdMediaSelection(val path:String,val label:String,val archiveBytes:Long=0)
@Composable
internal fun NativeMediaDialog(selection:WdMediaSelection,onClose:()->Unit) {
    val context=LocalContext.current
    val lifecycle=LocalLifecycleOwner.current.lifecycle
    val latestClose by rememberUpdatedState(onClose)
    var target by remember(selection){mutableStateOf<WdClient.MediaTarget?>(null)}
    var failed by remember(selection){mutableStateOf(false)}
    DisposableEffect(lifecycle){
        val observer=LifecycleEventObserver{_,event->if(event==Lifecycle.Event.ON_STOP)latestClose()}
        lifecycle.addObserver(observer)
        onDispose{lifecycle.removeObserver(observer)}
    }
    LaunchedEffect(selection){
        try{target=withContext(Dispatchers.IO){WdClient.mediaTarget(context.applicationContext,selection.path)}}
        catch(e:kotlinx.coroutines.CancellationException){throw e}
        catch(_:Exception){failed=true}
    }
    Dialog(onDismissRequest=onClose){
        Card(Modifier.fillMaxWidth()){
            Column(Modifier.padding(16.dp),verticalArrangement=Arrangement.spacedBy(12.dp)){
                Text(selection.label,style=MaterialTheme.typography.titleLarge)
                val t=target
                if(failed)Text("无法连接已配对的 Big。",color=MaterialTheme.colorScheme.error)
                else if(t==null)CircularProgressIndicator()
                else NativeMediaPlayer(t,selection.archiveBytes)
                TextButton(onClick=onClose){Text("关闭")}
            }
        }
    }
}
@OptIn(UnstableApi::class)
@Composable private fun NativeMediaPlayer(target:WdClient.MediaTarget,archiveBytes:Long){
    val context=LocalContext.current
    var failure by remember(target){mutableStateOf(false)}
    val player=remember(target,archiveBytes){
        val data=WdMediaDataSource.Factory(context.applicationContext,target,archiveBytes)
        ExoPlayer.Builder(context.applicationContext).setMediaSourceFactory(DefaultMediaSourceFactory(data)).build()
    }
    DisposableEffect(player){
        val listener=object:Player.Listener{
            override fun onPlayerError(error:PlaybackException){failure=true}
        }
        player.addListener(listener)
        player.setMediaItem(MediaItem.Builder().setUri(target.uri.toString())
            .setMimeType(if(archiveBytes>0)MimeTypes.VIDEO_MP4 else MimeTypes.APPLICATION_M3U8).build())
        player.prepare()
        player.playWhenReady=true
        onDispose{player.removeListener(listener);player.release()}
    }
    AndroidView(factory={PlayerView(it).apply {useController=true;this.player=player}},update={it.player=player},
        modifier=Modifier.fillMaxWidth().aspectRatio(16f/9f))
    if(failure)Text("播放暂不可用，请确认 Big 的直播或录像状态后重试。",color=MaterialTheme.colorScheme.error)
}
