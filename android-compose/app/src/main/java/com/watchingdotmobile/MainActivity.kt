package com.watchingdotmobile

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts.StartActivityForResult
import androidx.activity.viewModels
import dev.watchingdot.wd_android.*

class MainActivity : ComponentActivity() {
    private val model by viewModels<ChatModel>()
    private val documents = registerForActivityResult(StartActivityForResult()) {
        model.picked(if (it.resultCode == Activity.RESULT_OK) it.data?.data else null)
    }
    private fun document(message: Message?) {
        model.beginPicker(message?.seq)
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
        val actions = Actions(
            edit = { model.draft = it }, send = model::send, pick = ::document,
            pull = { model.pull() }, pair = model::pair, power = model::power, permission = ::permission,
            dismiss = { model.error = null }, clearSuccess = { model.success = null }
        )
        setContent {
            WatchingDot(model.snapshot, model.online, model.busy, model.draft, model.error, model.success, actions)
        }
    }
    override fun onStart() { super.onStart(); model.resume() }
    override fun onStop() { model.pause(); super.onStop() }
}
