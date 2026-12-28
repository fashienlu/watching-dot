package com.watchingdotmobile

import android.app.Activity
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.*
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts.StartActivityForResult
import androidx.activity.viewModels
import androidx.compose.runtime.*
import androidx.compose.material3.*
import androidx.compose.foundation.layout.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.core.view.WindowCompat
import dev.watchingdot.wd_android.*

class MainActivity : ComponentActivity() {
    private val model by viewModels<ChatModel>()
    private val documents = registerForActivityResult(StartActivityForResult()) {
        model.picked(if (it.resultCode == Activity.RESULT_OK) it.data?.data else null)
    }
    private fun document(message: Message?) {
        if(!model.beginPicker(message?.seq))return
        try {
            documents.launch(Intent(if (message == null) Intent.ACTION_OPEN_DOCUMENT else Intent.ACTION_CREATE_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                putExtra(Intent.EXTRA_LOCAL_ONLY, true)
                type = if (message == null) "*/*" else "application/octet-stream"
                if (message != null) putExtra(Intent.EXTRA_TITLE, message.body.substringAfterLast('/').take(180))
            })
        } catch (_: Exception) {
            model.picked(null)
            model.error = "无法打开系统文件选择器。"
        }
    }
    private fun permission(listener: Boolean) {
        val intent = when {
            listener -> Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)
            android.os.Build.VERSION.SDK_INT >= 26 -> Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
            else -> Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:" + packageName))
        }
        try { startActivity(intent) } catch (_: Exception) { model.error = "请在系统设置中管理 WD 的通知权限。" }
    }
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            var enrollment by remember { mutableStateOf(false) }
            val actions = Actions(
            edit = { model.draft = it }, send = model::send, pick = ::document,
            pull = { model.pull() }, pair = { enrollment=true }, power = model::power, permission = ::permission,
            dismiss = { model.error = null }, clearSuccess = { model.success = null },
            older = model::loadOlder
        )
            val appearance=remember{getSharedPreferences("wd-appearance",MODE_PRIVATE)}
            var theme by remember{mutableStateOf(appearance.getString("mode","system")?.takeIf{it in setOf("system","light","dark")}?:"system")}
            val dark=when(theme){"dark"->true;"light"->false;else->isSystemInDarkTheme()}
            SideEffect {
                window.decorView.setBackgroundColor(if(dark)android.graphics.Color.BLACK else android.graphics.Color.WHITE)
                val bars=WindowCompat.getInsetsController(window,window.decorView)
                bars.isAppearanceLightStatusBars=!dark
                bars.isAppearanceLightNavigationBars=!dark
            }
            if(enrollment && model.snapshot.paired==false) {
                var endpoint by remember { mutableStateOf("") }
                var pin by remember { mutableStateOf("") }
                var confirmed by remember { mutableStateOf(false) }
                var info by remember { mutableStateOf("") }
                var failed by remember { mutableStateOf(false) }
                LaunchedEffect(Unit) {
                    info=try { withContext(Dispatchers.IO) { model.enrollmentInfo() } } catch(_:Exception) { failed=true; "" }
                }
                val valid=runCatching { PublicEnrollmentPolicy.origin(endpoint); PublicEnrollmentPolicy.fingerprint(pin) }.isSuccess
                AlertDialog(onDismissRequest={enrollment=false},title={Text("Register this installation")},text={
                    Column(verticalArrangement=Arrangement.spacedBy(8.dp)) {
                        Text("Register the installation ID and proof SHA-256 on your own Watching Dot backend first. Verify the certificate fingerprint using an independent trusted channel.")
                        Text(if(failed) "Unable to generate registration information" else info.ifBlank { "Generating installation registration…" })
                        OutlinedTextField(endpoint,{endpoint=it;confirmed=false},label={Text("Private HTTPS origin")},singleLine=true)
                        OutlinedTextField(pin,{pin=it;confirmed=false},label={Text("Verified certificate SHA-256")},singleLine=true)
                        Row { Checkbox(confirmed,{confirmed=it});Text("I verified this certificate and registered this installation") }
                    }
                },confirmButton={ TextButton(enabled=valid&&confirmed&&info.isNotBlank()&&!model.busy,onClick={model.pair(endpoint,pin);enrollment=false}){Text("Connect")} },dismissButton={TextButton(onClick={enrollment=false}){Text("Cancel")}})
            }
            val provider=(application as? WdApp)?.directProvider
            val direct=provider?.enrolledConnection()
            LaunchedEffect(provider,direct!=null){provider?.awaitExpiry()}
            androidx.compose.runtime.CompositionLocalProvider(dev.watchingdot.wd_android.LocalDirectConnection provides direct) {
            WatchingDot(model.snapshot, model.online, model.busy, model.draft, model.error, model.success, actions,dark=dark,
                themeMode=theme,changeTheme={mode->if(mode in setOf("system","light","dark")){appearance.edit().putString("mode",mode).apply();theme=mode}})
            }
        }
    }
    override fun onStart() { super.onStart(); model.resume() }
    private var recovery: Job? = null
    override fun onResume() {
        super.onResume()
        recovery=lifecycleScope.launch(Dispatchers.IO) {
            WdMessagingService.recoverVisible(applicationContext){isActive}
        }
    }
    override fun onPause(){recovery?.cancel();super.onPause()}
    override fun onStop() { model.pause(); super.onStop() }
    override fun onDestroy(){
        if(isFinishing)(application as? WdApp)?.installDirect(null)
        super.onDestroy()
    }
}

