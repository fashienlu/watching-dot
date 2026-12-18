package wd.monitor;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.InputType;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

public final class MonitorActivity extends Activity {
    private static final int PERMISSIONS=81;
    private final Handler timer=new Handler(Looper.getMainLooper());
    private EditText endpoint, gateway, pin, token;
    private TextView state;
    private final Runnable update=new Runnable() {
        public void run() { state.setText(MonitorService.status); timer.postDelayed(this,750); }
    };
    @Override public void onCreate(Bundle bundle) {
        super.onCreate(bundle);
        int pad=(int)(20*getResources().getDisplayMetrics().density);
        LinearLayout column=new LinearLayout(this); column.setOrientation(LinearLayout.VERTICAL);
        column.setPadding(pad,pad,pad,pad);
        ScrollView scroll=new ScrollView(this); scroll.addView(column); setContentView(scroll);
        TextView title=new TextView(this); title.setText("中兴手机监控"); title.setTextSize(24); column.addView(title);
        TextView intro=new TextView(this);
        intro.setText("后摄像头和麦克风 · 1440p / 15 帧 · 手机时间和电池温度水印\n手机本地分段录像，可选向 Big 私网推流。温度过高会暂停，冷却后恢复。");
        column.addView(intro);
        endpoint=new EditText(this); endpoint.setSingleLine(true);
        endpoint.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_URI);
        endpoint.setHint("试验私网 RTMP/RTMPS 地址（留空则仅本地录像）");
        column.addView(endpoint,new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,ViewGroup.LayoutParams.WRAP_CONTENT));
        Enrollment.Values saved=Enrollment.load(this);
        gateway=new EditText(this);gateway.setSingleLine(true);gateway.setHint("Big 私网 HTTPS 地址（可留空）");gateway.setText(saved.endpoint());column.addView(gateway);
        pin=new EditText(this);pin.setSingleLine(true);pin.setHint("Big 证书 SHA-256");pin.setText(saved.pin());column.addView(pin);
        token=new EditText(this);token.setSingleLine(true);token.setHint("手机归档授权令牌");
        token.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_PASSWORD);
        token.setText(saved.token());token.setSaveEnabled(false);token.setAutofillHints();column.addView(token);
        Button start=new Button(this); start.setText("开始监控");
        start.setOnClickListener(v -> askAndStart()); column.addView(start);
        Button stop=new Button(this); stop.setText("停止监控");
        stop.setOnClickListener(v -> stopService(new Intent(this,MonitorService.class))); column.addView(stop);
        state=new TextView(this); state.setText(MonitorService.status); column.addView(state);
    }
    private String[] required() {
        return android.os.Build.VERSION.SDK_INT >= 33
            ? new String[]{Manifest.permission.CAMERA,Manifest.permission.RECORD_AUDIO,Manifest.permission.POST_NOTIFICATIONS}
            : new String[]{Manifest.permission.CAMERA,Manifest.permission.RECORD_AUDIO};
    }
    private void askAndStart() {
        String value=endpoint.getText().toString().trim();
        if(!BigEndpoint.allowed(value)) { endpoint.setError("仅允许 Big 的已知局域网或私网地址与非生产试验路径"); return; }
        for(String p:required()) {
            if(checkSelfPermission(p)!=PackageManager.PERMISSION_GRANTED) {
                requestPermissions(required(),PERMISSIONS); return;
            }
        }
        try {
            Enrollment.save(this,new Enrollment.Values(gateway.getText().toString().trim(),
                pin.getText().toString().trim(),token.getText().toString().trim()));
        } catch(Exception error) {
            gateway.setError("请检查 Big 私网地址、证书指纹和授权令牌");
            return;
        }
        startForegroundService(new Intent(this,MonitorService.class).putExtra("endpoint",value));
    }
    @Override public void onRequestPermissionsResult(int req,String[] ps,int[] results) {
        super.onRequestPermissionsResult(req,ps,results);
        if(req!=PERMISSIONS||results.length==0)return;
        for(int r:results) if(r!=PackageManager.PERMISSION_GRANTED) return;
        askAndStart();
    }
    @Override protected void onStart(){super.onStart();update.run();}
    @Override protected void onStop(){timer.removeCallbacks(update);super.onStop();}
}
