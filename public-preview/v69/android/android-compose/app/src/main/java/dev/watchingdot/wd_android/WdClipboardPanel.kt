package dev.watchingdot.wd_android

import android.content.*
import android.content.pm.PackageManager
import android.graphics.BitmapFactory
import android.os.PersistableBundle
import android.os.Process
import android.util.Base64
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONObject
import java.nio.ByteBuffer

private const val MAX_CLIP = 10_000_000
private const val CLIP_ID = "dev.watchingdot.clipboard.event"
private const val SENSITIVE = "android.content.extra.IS_SENSITIVE"
private val eventPattern = Regex("[0-9a-f]{64}")
private val imageTypes = setOf("image/png", "image/jpeg", "image/webp", "image/gif")
private val clipChanges = Mutex()

private class ClipItem(val mime: String, val data: ByteArray, val receivedId: String? = null) {
    fun json(): JSONObject {
        require(data.size in 1..MAX_CLIP)
        return JSONObject().put("kind", if (mime == "text/plain") "text" else "image")
            .put("mime", mime).put("bytes", Base64.encodeToString(data, Base64.NO_WRAP))
            .put("receivedId", receivedId)
    }
}

private fun clipImage(mime: String, bytes: ByteArray): ClipItem {
    require(mime in imageTypes && bytes.size in 1..MAX_CLIP)
    val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
    require(options.outMimeType == mime && options.outWidth > 0 && options.outHeight > 0 &&
        options.outWidth.toLong() * options.outHeight <= 16_000_000)
    return ClipItem(mime, bytes)
}

private fun readClip(c: Context, clip: ClipData, after: String?): ClipItem? {
    if (clip.itemCount != 1) return null
    val item = clip.getItemAt(0)
    val extras = clip.description.extras
    val tag = extras?.getString(CLIP_ID)
    if (tag != null && (tag != after || !eventPattern.matches(tag))) return null
    if (tag == null && extras?.getBoolean(SENSITIVE, false) == true) return null
    if (item.intent != null) return null
    val uri = item.uri
    if (uri != null) {
        // Clipboard items are untrusted. Never use WD's own file access on their behalf.
        if (tag != null || uri.scheme != "content" || uri.authority == c.packageName + ".wdclipboard" ||
            !clip.description.hasMimeType("image/*") ||
            c.checkUriPermission(uri, Process.myPid(), Process.myUid(),
                Intent.FLAG_GRANT_READ_URI_PERMISSION) != PackageManager.PERMISSION_GRANTED) return null
        val mime = c.contentResolver.getType(uri)?.takeIf { it in imageTypes } ?: return null
        return clipImage(mime, WdClient.readBounded(c.contentResolver.openInputStream(uri) ?: return null, MAX_CLIP))
    }
    val text = item.text?.toString() ?: return null
    if (text.isEmpty() || text.length > MAX_CLIP || '\u0000' in text) return null
    return ClipItem("text/plain", text.toByteArray(Charsets.UTF_8), tag)
}

private fun parseClip(packet: JSONObject): ClipItem {
    require(packet.getString("origin") == "desktop" && eventPattern.matches(packet.getString("id")))
    val bytes = Base64.decode(packet.getString("bytes"), Base64.NO_WRAP)
    require(bytes.size in 1..MAX_CLIP)
    val mime = packet.getString("mime")
    if (packet.getString("kind") == "image") return clipImage(mime, bytes)
    require(packet.getString("kind") == "text" && mime == "text/plain" && 0.toByte() !in bytes)
    Charsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes))
    return ClipItem(mime, bytes)
}

private class ClipboardLink(val c: Context, val peer: Pair<String, String>) {
    private val epoch = WdPower.ticket(c)
    private val manager = checkNotNull(c.getSystemService(ClipboardManager::class.java))
    private var session: String? = null
    private var after: String? = null
    var queued by mutableIntStateOf(0)
    var ready by mutableStateOf(false)
    var status by mutableStateOf("双方开启后，仅同步此页在前台时的新复制内容。")
    private val listener = ClipboardManager.OnPrimaryClipChangedListener { queued++ }
    private var listening = false

    fun listen(on: Boolean) {
        if (listening == on) return
        if (on) manager.addPrimaryClipChangedListener(listener)
        else manager.removePrimaryClipChangedListener(listener)
        listening = on
        queued = 0
    }
    fun forget() {
        listen(false)
        ready = false
        session = null
        after = null
        WdClipboardProvider.clear(c)
    }

    private suspend fun request(body: JSONObject? = null, key: String? = null, cursor: String? = null) =
        withContext(Dispatchers.IO) {
            WdPower.during(c, epoch) {
                val route = if (key == null) "sync" else "content"
                val suffix = cursor?.let { "?after=" + it } ?: ""
                val req = JSONObject().put("path", "/api/wd/v1/device/clipboard-" + route + suffix)
                    .put("method", if (body == null) "GET" else "POST")
                    .put("body", body).put("clipSession", key)
                val result = WdClient.clipboardHttp(c, peer, req)
                if (body != null && key != null) { check(result.isEmpty()); JSONObject() }
                else JSONObject(result.toString(Charsets.UTF_8))
            }
        }

    suspend fun toggle(on: Boolean) = clipChanges.withLock {
        val state = request(JSONObject().put("enabled", on))
        check(state.getString("device") == peer.first && state.getBoolean("enabled") == on)
    }

    suspend fun tick(foreground: () -> Boolean) {
        val state = request()
        check(state.getString("device") == peer.first && state.getBoolean("enabled"))
        if (!state.getBoolean("ready")) {
            forget()
            status = "等待 Big 在本机对应的配对项开启同步。"
            return
        }
        val key = state.getString("session")
        check(eventPattern.matches(key))
        if (session != key) { forget(); session = key }
        if (!foreground()) return
        ready = true
        listen(true)
        status = "正在前台同步文本与图片，最多 10 MB。"
        if (queued != 0) {
            queued = 0
            val clip = manager.primaryClip ?: return
            val body = withContext(Dispatchers.IO) { readClip(c, clip, after)?.json() }
            val supportsReceipt = state.optBoolean("idempotentSend", false)
            if (body != null && supportsReceipt && !body.has("receivedId")) {
                body.put("sendId", java.util.UUID.randomUUID().toString().replace("-", ""))
            }
            if (!foreground() || queued != 0) return
            if (body == null) { status = "已跳过敏感、已同步或不支持的内容。"; return }
            try {
                request(body, key)
            } catch (e: java.io.IOException) {
                // Never retry against a legacy server or after permission/focus disappears.
                if (!body.has("sendId") || e is javax.net.ssl.SSLException || !foreground() || queued != 0) throw e
                delay(250)
                if (!foreground() || queued != 0) throw e
                request(body, key)
            }
            status = if (body.has("receivedId")) "已接收，未回传为新内容。" else "已发送。"
            return
        }
        val packet = request(key = key, cursor = after).optJSONObject("clipboard") ?: return
        val id = packet.getString("id")
        if (id == after) return
        val item = withContext(Dispatchers.IO) { parseClip(packet) }
        val expiry = packet.getLong("expiresAt")
        if (!foreground() || queued != 0 || expiry <= System.currentTimeMillis() / 1000) return
        WdPower.requireCurrent(c, epoch)
        WdClipboardProvider.clear(c)
        val clip = if (item.mime == "text/plain") ClipData.newPlainText("WD", item.data.toString(Charsets.UTF_8))
        else ClipData("WD", arrayOf(item.mime), ClipData.Item(WdClipboardProvider.publish(c, item.mime, item.data, expiry)))
        clip.description.extras = PersistableBundle().apply {
            putString(CLIP_ID, id)
            putBoolean(SENSITIVE, true)
        }
        manager.setPrimaryClip(clip)
        after = id
        status = "已接收。"
    }
}

@Composable internal fun WdClipboardPanel(state: Snapshot) {
    val c = LocalContext.current.applicationContext
    val view = LocalView.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val lifecycleState by lifecycle.currentStateFlow.collectAsState()
    val focus = LocalWindowInfo.current.isWindowFocused && lifecycleState == Lifecycle.State.RESUMED
    val allowed = state.allows("events:read") && state.allows("message:write")
    var link by remember { mutableStateOf<ClipboardLink?>(null) }
    var enabled by remember(link) { mutableStateOf(false) }
    var revokePending by remember(link) { mutableStateOf(false) }
    LaunchedEffect(allowed) {
        link = if (!allowed) null else runCatching {
            val peer = withContext(Dispatchers.IO) { WdClient.clipboardPeer(c) }
            check(peer.first.matches(Regex("[a-f0-9]{32}")))
            ClipboardLink(c, peer)
        }.getOrNull()
    }
    val selected = link
    if (selected == null || !allowed) {
        Text("剪贴板同步需要已配对的 Big 和读写消息权限。")
        return
    }
    DisposableEffect(selected, focus, enabled) {
        if (!focus) {
            selected.forget()
            enabled = false
        }
        onDispose { selected.listen(false) }
    }
    LaunchedEffect(selected, enabled) {
        if (!enabled) return@LaunchedEffect
        try {
            selected.status = "正在确认授权…"
            selected.toggle(true)
            while (isActive) {
                if (view.hasWindowFocus() && lifecycle.currentState == Lifecycle.State.RESUMED) {
                    selected.tick { view.hasWindowFocus() && lifecycle.currentState == Lifecycle.State.RESUMED && enabled }
                }
                delay(3000)
            }
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { selected.status = "同步已停止，请检查连接、授权或剪贴板格式。" }
        finally {
            selected.forget()
            revokePending = true
            enabled = false
            withContext(NonCancellable) {
                try { selected.toggle(false) }
                catch (_: Exception) { selected.status = "本机已停止，服务端关闭未确认。" }
                finally { revokePending = false }
            }
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text("剪贴板同步 · 已配对的 Big", style = MaterialTheme.typography.titleMedium)
        Text("本机配对 ID " + selected.peer.first, style = MaterialTheme.typography.bodySmall)
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text("仅在此页前台同步，离开即关闭")
            Switch(enabled = focus && !revokePending, checked = enabled, onCheckedChange = {
                if (!it) { selected.forget(); selected.status = "本机已停止同步。" }
                enabled = it
            })
        }
        Text(if (!focus) "当前窗口不在前台，已停止同步。" else selected.status)
        Button(enabled = enabled && focus && selected.ready, onClick = { selected.queued++ }) {
            Text("发送当前剪贴板")
        }
    }
}
