package wd.monitor;

import android.app.*;
import android.content.*;
import android.content.pm.ServiceInfo;
import android.graphics.Color;
import android.graphics.Typeface;
import android.media.MediaExtractor;
import android.media.MediaCodec;
import android.media.MediaFormat;
import android.media.MediaRecorder;
import android.os.*;
import com.pedro.common.AudioCodec;
import com.pedro.common.ConnectChecker;
import com.pedro.common.VideoCodec;
import com.pedro.encoder.input.gl.render.filters.object.TextFilterRender;
import com.pedro.encoder.input.sources.video.Camera2Source;
import com.pedro.encoder.input.video.CameraCallbacks;
import com.pedro.encoder.input.video.CameraHelper;
import com.pedro.encoder.CodecErrorCallback;
import com.pedro.encoder.utils.CodecUtil;
import com.pedro.encoder.input.sources.audio.MicrophoneSource;
import com.pedro.library.base.recording.RecordController;
import com.pedro.library.rtmp.RtmpStream;

import java.io.File;
import java.time.LocalDateTime;
import java.time.format.DateTimeFormatter;
import java.util.Locale;
import java.util.UUID;

public final class MonitorService extends Service {
    private static final String CHANNEL="zte-monitor-candidate", STOP="wd.monitor.stop";
    private static final int NOTIFICATION=423;
    private static final long SEGMENT_MS=30L*60*1000, MIN_START_BYTES=1100L*1024*1024, MIN_RUN_BYTES=200L*1024*1024;
    private static final DateTimeFormatter CAPTION=DateTimeFormatter.ofPattern("uuuu-MM-dd HH:mm:ss");
    private static final DateTimeFormatter FILE_DATE=DateTimeFormatter.ofPattern("uuuuMMdd-HHmmss");
    static volatile String status="已停止";
    private HandlerThread processing;
    private Handler worker;
    private volatile boolean shutDown;
    private PowerManager manager;
    private PowerManager.WakeLock wake;
    private File archive;
    private String endpoint;
    private ThermalPolicy policy;
    private Integer temp;
    private Integer thermal;
    private GatewayControl control;
    private SegmentOffload offload;
    private boolean captureEnabled=true;
    private String stage="waiting-safe";
    private boolean sampleFailed;
    private RtmpStream stream;
    private SafeCaption caption;
    private File part;
    private String segmentId;
    private long segmentStart, nextConnectionAttempt, connectionStarted, nextSample, nextNotify, frameReadyAt;
    private boolean live, connecting, authError, segmentWriting;
    private long lastVideoFrame;
    private int generation, failedConnections;
    private String captureLabel="等待首次温度检测", transportLabel="仅本机录像";
    private long nextCaptureAttempt;
    private final Runnable pulse=new Runnable(){
        @Override public void run() {
            if(shutDown)return;
            try { pulseOnce(SystemClock.elapsedRealtime()); }
            catch(Exception e) { stopPipeline(); captureLabel="监控异常已停止（"+e.getClass().getSimpleName()+"）"; publish(); stopSelf(); return; }
            if(!shutDown)worker.postDelayed(this,1000);
        }
    };

    @Override public IBinder onBind(Intent intent){return null;}
    @Override public int onStartCommand(Intent intent,int flags,int startId){
        if(intent!=null&&STOP.equals(intent.getAction())) { stopSelf(); return START_NOT_STICKY; }
        if(worker!=null)return START_NOT_STICKY;
        endpoint=intent==null?"":intent.getStringExtra("endpoint");
        if(endpoint==null)endpoint="";
        if(!BigEndpoint.allowed(endpoint)){stopSelf();return START_NOT_STICKY;}
        transportLabel=endpoint.isEmpty()?"仅本机录像":"推流待启动";
        NotificationManager nm=getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel(CHANNEL,"中兴监控状态",NotificationManager.IMPORTANCE_LOW));
        startForeground(NOTIFICATION,notification("启动中"),ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA|ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE);
        manager=getSystemService(PowerManager.class);
        wake=manager.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK,"wd.monitor:camera");
        wake.setReferenceCounted(false);
        wake.acquire();
        policy=new ThermalPolicy();
        archive=new File(getFilesDir(),"segments");
        processing=new HandlerThread("zte-monitor-worker"); processing.start();
        worker=new Handler(processing.getLooper());
        Enrollment.Values enrollment=Enrollment.load(this);
        if(!enrollment.endpoint().isEmpty()){
            try {
                PrivateGateway privateGateway=new PrivateGateway(enrollment.endpoint(),enrollment.pin(),enrollment.token());
                offload=new SegmentOffload(archive,new File(getFilesDir(),"archive-receipts"),privateGateway,Enrollment.validFrom(this));
                control=new GatewayControl(privateGateway,c->worker.post(()->remoteAction(c)));
            }catch(Exception invalid){transportLabel+=" · Big 归档授权不可用";}
        }
        worker.post(pulse);
        return START_NOT_STICKY;
    }

    private void pulseOnce(long now) throws Exception {
        if(now>=nextSample) {
            nextSample=now+5_000;
            Intent b=registerReceiver(null,new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
            int value=b==null?Integer.MIN_VALUE:b.getIntExtra(BatteryManager.EXTRA_TEMPERATURE,Integer.MIN_VALUE);
            temp=value==Integer.MIN_VALUE?null:value;
            thermal=manager.getCurrentThermalStatus();
            sampleFailed=temp==null||temp < -300||temp > 800||thermal==null||thermal<0||thermal>6;
            ThermalPolicy.Result result=policy.accept(now,temp,thermal);
            if(result.event()==ThermalPolicy.Event.STOP_CAPTURE)stopPipeline();
            if(!captureEnabled){
                stage="off";captureLabel="已远程暂停 · 等待启动";
                if(now>=nextNotify){nextNotify=now+5000;publish();}
                return;
            }
            if(result.state()!=ThermalPolicy.State.RECORDING) {
                stage=result.state()==ThermalPolicy.State.COOLING?"cooling":"waiting-safe";
                captureLabel=result.state()==ThermalPolicy.State.WAITING_SAFE ? "等待安全温度（≤ 36°C）"
                    : "温控暂停："+explain(result.cause())+"，冷却后自动恢复";
            } else if(stream==null && !sampleFailed && temp<=360 && thermal<2 && now>=nextCaptureAttempt) {
                try { openPipeline(now); }
                catch(Exception ex) { captureFailed("无法启动后摄或编码（"+ex.getClass().getSimpleName()+"）"); }
            } else if(stream==null && now>=nextCaptureAttempt){stage="waiting-safe";captureLabel="等待安全温度（≤ 36°C）";
            }
        }
        if(captureEnabled&&stream!=null){
            if(!archive.isDirectory()||archive.getUsableSpace()<MIN_RUN_BYTES)throw new IllegalStateException("archive space");
            if((!segmentWriting&&now>=frameReadyAt)||(lastVideoFrame>0&&now-lastVideoFrame>=12_000))captureFailed("视频帧中断，检查摄像头及编码格式");
            if(stream!=null) {
                if(now-segmentStart>=SEGMENT_MS)rotate(now);
                if(caption!=null)caption.setLabel(captionText());
                if(segmentWriting&&!endpoint.isEmpty()&&!authError) {
                    if(connecting&&now-connectionStarted>20_000)onNetworkFailure(generation,false);
                    if(!live&&!connecting&&now>=nextConnectionAttempt)startNetwork(now);
                }
            }
        }
        if(now>=nextNotify) {nextNotify=now+5_000;publish();}
    }
    private String captionText(){
        return LocalDateTime.now().format(CAPTION)+"   "+(sampleFailed?"-- °C":String.format(Locale.ROOT,"%.1f °C",temp/10f));
    }

    private void openPipeline(long now) throws Exception {
        if((!archive.exists()&&!archive.mkdirs())||!archive.isDirectory()||archive.getUsableSpace()<MIN_START_BYTES)
            throw new IllegalStateException("insufficient local space");
        if(shutDown)return;
        int id=++generation;
        Camera2Source camera=new Camera2Source(this);
        stream=new RtmpStream(this,new ConnectChecker(){
            @Override public void onConnectionStarted(String ignored) {}
            @Override public void onConnectionSuccess() { deliver(id,()->{live=true;connecting=false;failedConnections=0;transportLabel="Big 推流已连接";publish();}); }
            @Override public void onConnectionFailed(String ignored) {deliver(id,()->onNetworkFailure(id,false));}
            @Override public void onDisconnect() {deliver(id,()->{if(live||connecting)onNetworkFailure(id,false);});}
            @Override public void onAuthError(){deliver(id,()->onNetworkFailure(id,true));}
            @Override public void onAuthSuccess(){}
        },camera,new MicrophoneSource(MediaRecorder.AudioSource.MIC));
        camera.setCameraCallback(new CameraCallbacks(){
            @Override public void onCameraChanged(CameraHelper.Facing ignored){}
            @Override public void onCameraOpened(){}
            @Override public void onCameraError(String ignored){deliver(id,()->captureFailed("后摄启动失败或被占用"));}
            @Override public void onCameraDisconnected(){deliver(id,()->captureFailed("后摄已断开"));}
        });
        stream.setEncoderErrorCallback(new CodecErrorCallback(){
            @Override public void onCodecError(CodecUtil.CodecTypeError type,MediaCodec.CodecException ignored){
                deliver(id,()->captureFailed("编码器错误"));
            }
            @Override public boolean onEncodeError(CodecUtil.CodecTypeError type,IllegalStateException ignored){
                deliver(id,()->captureFailed("编码器异常"));return false;
            }
        });
        stream.setFpsListener(fps->deliver(id,()->{if(fps>0)lastVideoFrame=SystemClock.elapsedRealtime();}));
        stream.getGlInterface().setRenderErrorCallback(ignored->deliver(id,()->captureFailed("水印渲染失败")));
        stream.setVideoCodec(VideoCodec.H264);
        stream.setAudioCodec(AudioCodec.AAC);
        // No separate record dimensions: upstream feeds the same one encoded video stream to RTMP and the muxer.
        if(!stream.prepareVideo(2560,1440,3_000_000,15,2,0)||!stream.prepareAudio(48_000,false,96_000))
            throw new IllegalStateException("unsupported encoder settings");
        // This dedicated rear camera is physically mounted landscape (90 degrees).
        // Pin the camera source transform, not the encoded frame or watermark.
        stream.getGlInterface().setOrientationConfig(
                new com.pedro.encoder.input.sources.OrientationConfig(
                        270, false, com.pedro.encoder.input.sources.OrientationForced.NONE));
        caption=new SafeCaption();
        caption.setLabel(captionText());
        stream.getGlInterface().setFilter(caption);
        failedConnections=0;authError=false;live=false;connecting=false;nextConnectionAttempt=now;lastVideoFrame=0;
        openSegment(now);
        stage="starting";captureLabel="正在等待首个后摄画面";
        publish();
    }
    private void openSegment(long now) throws Exception {
        int id=generation;
        segmentId=UUID.randomUUID().toString();
        final String sid=segmentId;
        String name=LocalDateTime.now().format(FILE_DATE)+"-"+sid.substring(0,8);
        part=new File(archive,name+".partial");
        segmentStart=now; frameReadyAt=now+20_000;segmentWriting=false;
        stream.startRecord(part.getAbsolutePath(), new RecordController.Listener(){
            @Override public void onStatusChange(RecordController.Status recordStatus) {
                if(recordStatus==RecordController.Status.RECORDING)
                    deliver(id,()->{if(sid.equals(segmentId)){segmentWriting=true; stage="recording"; captureLabel="正在本地录像 · 1440p15";publish();}});
            }
            @Override public void onError(Exception ignored){deliver(id,()->{if(sid.equals(segmentId))captureFailed("本地录像写入异常");});}
        });
        stream.requestKeyframe();
    }

    private void rotate(long now)throws Exception {
        if(archive.getUsableSpace()<MIN_START_BYTES) throw new IllegalStateException("insufficient space for next segment");
        boolean ready=stream.stopRecord();
        finalizeSegment();
        if(!ready)throw new IllegalStateException("could not prepare next segment");
        // Without a live wire, stopping the only sink resets upstream GL; re-queue the watermark before starting.
        if(!stream.isStreaming()){
            // This dedicated rear camera is physically mounted landscape (90 degrees).
        // Pin the camera source transform, not the encoded frame or watermark.
        stream.getGlInterface().setOrientationConfig(
                new com.pedro.encoder.input.sources.OrientationConfig(
                        270, false, com.pedro.encoder.input.sources.OrientationForced.NONE));
        caption=new SafeCaption();
            caption.setLabel(captionText());
            stream.getGlInterface().setFilter(caption);
        }
        openSegment(now);
    }
    private void finalizeSegment(){
        File from=part;part=null;segmentId=null;
        if(from==null||!from.isFile()||from.length()<=0)return;
        boolean video=false,audio=false;
        MediaExtractor extractor=new MediaExtractor();
        try {
            extractor.setDataSource(from.getAbsolutePath());
            for(int i=0;i<extractor.getTrackCount();i++){
                String mime=extractor.getTrackFormat(i).getString(MediaFormat.KEY_MIME);
                if("video/avc".equals(mime))video=true;
                if("audio/mp4a-latm".equals(mime))audio=true;
            }
        } catch(Exception ignored) { return; } finally {extractor.release();}
        if(video&&audio)from.renameTo(new File(archive,from.getName().replace(".partial",".mp4")));
    }
    private void deliver(int id,Runnable callback) {
        if(worker!=null&&!shutDown)worker.post(()->{if(id==generation&&stream!=null&&!shutDown)callback.run();});
    }
    private void startNetwork(long now) {
        connecting=true;connectionStarted=now;transportLabel="正在连接 Big";
        try { stream.startStream(endpoint); }
        catch(Exception ignored){onNetworkFailure(generation,false);}
    }
    private void onNetworkFailure(int id,boolean denied){
        if(stream==null||id!=generation||(!live&&!connecting))return;
        live=false;connecting=false;authError=denied;
        nextConnectionAttempt=SystemClock.elapsedRealtime()+Math.min(60_000,5_000L << Math.min(4,failedConnections++));
        transportLabel=denied?"Big 拒绝推流，仍在本地录像":"Big 推流未连接，仍在本地录像";
        if(stream.isStreaming())try{stream.stopStream();}catch(Exception ignored){}
        publish();
    }
    private void captureFailed(String why) {
        stopPipeline(); nextCaptureAttempt=SystemClock.elapsedRealtime()+60_000;
        stage="error";captureLabel=why+"；一分钟后重试"; publish();
    }
    private void stopPipeline(){
        ++generation;
        RtmpStream old=stream;
        stream=null;caption=null;live=false;connecting=false;
        if(old!=null) {
            try {if(old.isRecording())old.stopRecord();}catch(Exception ignored){}
            try {old.release();}catch(Exception ignored){}
        }
        finalizeSegment();
        transportLabel=endpoint.isEmpty()?"仅本机录像":"推流已暂停";
    }
    private static String explain(ThermalPolicy.Cause c){
        return switch(c){case BATTERY_LIMIT->"电池温度达到 39°C";case ANDROID_THERMAL->"Android 报告热负载过高";
            case RAPID_RISE->"温度快速升高";case TELEMETRY_LOST->"温度读数连续丢失";default->"等待降温";};
    }
    private void remoteAction(GatewayControl.Command cmd){
        if(shutDown||control==null)return;
        try{
            if("stop".equals(cmd.action())){
                captureEnabled=false;stopPipeline();stage="off";captureLabel="已远程暂停 · 等待启动";
            }else {
                if("restart".equals(cmd.action()))stopPipeline();
                captureEnabled=true;nextCaptureAttempt=0;nextSample=0;
                if(stream==null){stage="waiting-safe";captureLabel="等待安全温度（≤ 36°C）";}
            }
            control.acknowledge(cmd,true);publish();
        }catch(Exception err){control.acknowledge(cmd,false);stage="error";publish();}
    }

    private void publish(){
        if(shutDown)return;
        status=captureLabel+" · "+(sampleFailed||temp==null?"温度未知":String.format(Locale.ROOT,"%.1f °C",temp/10f))+" · "+transportLabel;
        if(offload!=null)status+=" · "+offload.status();
        if(control!=null){
            control.update(new GatewayControl.State(stage,captureEnabled,sampleFailed?null:temp,
                sampleFailed?null:thermal,offload==null?0:offload.queued()));
            if(!control.online())status+=" · 控制桥未连接";
        }
        getSystemService(NotificationManager.class).notify(NOTIFICATION,notification(status));
    }
    private Notification notification(String summary){
        PendingIntent stop=PendingIntent.getService(this,1,new Intent(this,MonitorService.class).setAction(STOP),PendingIntent.FLAG_IMMUTABLE);
        PendingIntent open=PendingIntent.getActivity(this,0,new Intent(this,MonitorActivity.class),PendingIntent.FLAG_IMMUTABLE);
        return new Notification.Builder(this,CHANNEL).setSmallIcon(android.R.drawable.ic_menu_camera)
            .setContentTitle("中兴手机监控").setContentText(summary).setStyle(new Notification.BigTextStyle().bigText(summary))
            .setContentIntent(open).setOnlyAlertOnce(true).setOngoing(true)
            .addAction(new Notification.Action.Builder(null,"停止",stop).build()).build();
    }
    @Override public void onDestroy(){
        shutDown=true;
        if(control!=null)control.close();if(offload!=null)offload.close();
        status="已停止";
        if(worker!=null){worker.removeCallbacksAndMessages(null);worker.post(()->{
            try{stopPipeline();}finally{if(wake!=null&&wake.isHeld())wake.release();processing.quitSafely();}
        });}
        stopForeground(STOP_FOREGROUND_REMOVE);
        super.onDestroy();
    }
    private static final class SafeCaption extends TextFilterRender {
        synchronized void setLabel(String text){
            setText(text,52f,Color.WHITE,0xbb131313,Typeface.MONOSPACE);
            setScale(40f,5f);
            setPosition(2f,2f);
        }
        @Override protected synchronized void drawFilter(){super.drawFilter();}
    }
}
