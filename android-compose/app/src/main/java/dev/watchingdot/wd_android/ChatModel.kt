package dev.watchingdot.wd_android

import android.app.Application
import android.app.NotificationManager
import android.net.Uri
import android.provider.OpenableColumns
import androidx.compose.runtime.*
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.*
import org.json.JSONObject
import java.security.MessageDigest
import java.util.UUID

internal data class Message(val seq: Long, val outgoing: Boolean, val body: String, val file: Boolean, val at: Long = 0, val notification: Boolean = false,val sourceApp:String="",val noticeTitle:String="",val noticeType:String="",val noticeState:String="",val rgba32:String="")
internal data class Snapshot(
    val powered: Boolean = false, val paired: Boolean? = null,
    val scopes: Set<String> = emptySet(), val messages: List<Message> = emptyList(),
    val listener: String = "unknown", val post: Boolean = false, val overflow: Boolean = false
) {
    fun allows(scope: String) = powered && paired == true && scope in scopes
}

internal class RetryIds {
    private val retries = mutableMapOf<Boolean, Pair<ByteArray, String>>()
    fun next(label: String, bytes: ByteArray?): String {
        val digest = MessageDigest.getInstance("SHA-256")
        digest.update(label.toByteArray())
        digest.update(0.toByte())
        if (bytes != null) digest.update(bytes)
        val hash = digest.digest()
        val file = bytes != null
        val id = retries[file]?.takeIf { it.first.contentEquals(hash) }?.second ?: UUID.randomUUID().toString()
        retries[file] = hash to id
        return id
    }
    fun accepted(file: Boolean) { retries.remove(file) }
}

internal class ChatModel(private val app: Application) : AndroidViewModel(app) {
    var snapshot by mutableStateOf(Snapshot())
        private set
    var draft by mutableStateOf("")
    var busy by mutableStateOf(false)
        private set
    var online by mutableStateOf<Boolean?>(null)
        private set
    var error by mutableStateOf<String?>(null)
    var success by mutableStateOf<String?>(null)
    private val ids = RetryIds()
    private var pickerTicket: Long? = null
    private var saveSeq: Long? = null
    private var foreground: Job? = null

    private fun read(): Snapshot {
        val settings = JSONObject(WdClient.settings(app))
        val scopes = settings.getJSONArray("scopes")
        val allowed = (0 until scopes.length()).map { scopes.getString(it) }.toSet()
        val paired = settings.getBoolean("paired")
        val messages = if (paired && "events:read" in allowed) {
            val events = WdClient.conversation(app)
            (events.length() - 1 downTo 0).mapNotNull { i ->
                val e = events.getJSONObject(i)
                val kind = e.optString("kind")
                if(e.optString("id").startsWith("wdack."))return@mapNotNull null
                if(e.optString("id").startsWith("wdnotice.") && e.optString("source")=="big"){
                    val notice=runCatching { JSONObject(e.getString("body").removePrefix("WDN1 ")) }.getOrNull()?:return@mapNotNull null
                    return@mapNotNull Message(e.getLong("seq"),false,notice.optString("title")+" · "+notice.optString("body"),false,e.optLong("at"),true)
                }
                if (kind !in setOf("text", "message", "attachment", "notification")) return@mapNotNull null
                val file = kind == "attachment"
                Message(e.getLong("seq"), e.optString("source") != "big",
                    if (file) e.getJSONObject("attachment").getString("name") else e.optString("body"), file, e.optLong("publishedAt",e.optLong("at")), kind == "notification",
                    e.optString("app"),e.optString("title"),e.optString("notificationType").ifBlank{if(kind=="notification")"未知" else ""},
                    when(e.optJSONObject("capture")?.optString("state")){"posted"->"发布";"updated"->"更新";"removed"->"移除";else->""},
                    e.optJSONObject("capture")?.optString("rgba32").orEmpty())
            }
        } else emptyList()
        return Snapshot(WdPower.enabled(app), paired, allowed, messages, WdNotificationAccess.state(app),
            app.getSystemService(NotificationManager::class.java).areNotificationsEnabled(), settings.optBoolean("overflow"))
    }

    fun resume() {
        if (foreground?.isActive == true) return
        foreground = viewModelScope.launch {
            try {
                snapshot = withContext(Dispatchers.IO) { read().also { if (it.powered && it.paired == true) WdClient.schedule(app) } }
            } catch (e: CancellationException) { throw e }
            catch (_: Exception) { error = "无法读取本机状态，请重试。" }
            while (isActive) {
                if (busy) { delay(750); continue }
                if (snapshot.paired == null) {
                    delay(8000)
                    try { snapshot = withContext(Dispatchers.IO) { read() } }
                    catch (e: CancellationException) { throw e }
                    catch (_: Exception) { continue }
                }
                if (snapshot.allows("events:read")) pull(true)
                delay(if (online == false) 25_000 else 8_000)
            }
        }
    }
    fun pause() { foreground?.cancel(); foreground = null }

    private fun act(automatic: Boolean = false, powered: Boolean = true, accepted: () -> Unit = {},
                    operation: () -> String?) {
        if (busy) return
        busy = true
        if (!automatic) { error = null; success = null }
        val ticket = WdPower.ticket(app)
        viewModelScope.launch {
            try {
                val message = withContext(Dispatchers.IO) {
                    if (powered) WdPower.during(app, ticket, operation) else operation()
                }
                accepted()
                if (powered) online = true
                if (message?.contains("未保存") == true) error = message else if (message != null) success = message
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) {
                if (powered && (automatic || e is java.io.IOException || e is WdClient.TransportError)) online = false
                if (!automatic || e is WdClient.ScopeDenied || e is WdClient.TransportError && e.code in listOf(401,403)) {
                    error = when (e) {
                        is WdAttachmentRead.Empty -> "不能发送空文件。"
                        is WdAttachmentRead.TooLarge -> "文件超过 8 MiB。"
                        is WdClient.ScopeDenied -> "当前配对没有此项权限。"
                        is WdClient.NotEnrolled -> "请先在设置中配对 Big。"
                        is WdPower.Disabled -> "WD 已关闭，此操作已停止。"
                        is WdClient.TransportError -> when (e.code) {
                            401,403 -> "Big 拒绝访问，请核对设备登记。"
                            413 -> "文件超过 8 MiB。"
                            429 -> "Big 暂时限制请求，稍后自动重试刷新。"
                            else -> "服务未确认，请核对记录。"
                        }
                        else -> "未能确认操作结果，请核对记录后再试。"
                    }
                }
            } catch (_: LinkageError) { error = "本机协议组件不可用。" }
            finally {
                try { snapshot = withContext(Dispatchers.IO) { read() } }
                catch (e: CancellationException) { throw e }
                catch (_: Exception) { error = "无法读取本机状态，保留上次记录。" }
                finally { busy = false }
            }
        }
    }
    fun pull(automatic: Boolean = false) = act(automatic) {
        WdClient.pullOnly(app)
        if (automatic) null else "已刷新"
    }
    fun pair() = act {
        if (!JSONObject(WdClient.settings(app)).getBoolean("paired")) WdClient.login(app, WdMesh.DEFAULT_ENDPOINT, "")
        WdClient.schedule(app)
        "已配对 Big"
    }
    fun power(value: Boolean) = act(powered = false, accepted = { online = null }) {
        check(WdPower.set(app, value) == value)
        if (value) "WD 已开启" else "WD 已关闭"
    }
    private fun deliver(label: String, data: ByteArray?): String {
        val id = ids.next(label, data)
        val raw = if (data == null) WdClient.text(app, label, id) else WdClient.upload(app, label, data, id)
        val stored = WdClient.verifyReceipt(app, raw, id, data, label)
        ids.accepted(data != null)
        return if (stored) "Big 已接收" else "Big 已接收，本机未保存，请勿重复发送"
    }
    fun send() {
        val body = draft
        if (body.isBlank() || body.toByteArray().size > 16384) { error = "请输入不超过 16 KiB 的消息。"; return }
        act(accepted = { if (draft == body) draft = "" }) { deliver(body, null) }
    }
    fun beginPicker(seq: Long?) {
        pickerTicket = WdPower.ticket(app)
        saveSeq = seq
    }
    fun picked(uri: Uri?) {
        val ticket = pickerTicket
        val seq = saveSeq
        pickerTicket = null
        saveSeq = null
        if (uri == null) return
        if (ticket == null || busy) { error = "文件操作已过期，请重新选择。"; return }
        act {
            WdPower.requireCurrent(app, ticket)
            require(uri.scheme == "content" && uri.authority != app.packageName + ".clipboard")
            val resolver = app.contentResolver
            fun readUri() = WdAttachmentRead.read(checkNotNull(resolver.openInputStream(uri))) { WdPower.requireOn(app) }
            if (seq == null) {
                val name = checkNotNull(resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
                    null, null, null)).use { cursor ->
                    check(cursor.moveToFirst())
                    val col = cursor.getColumnIndex(OpenableColumns.SIZE)
                    if (col >= 0 && !cursor.isNull(col)) WdAttachmentRead.validateKnownSize(cursor.getLong(col))
                    cursor.getString(cursor.getColumnIndexOrThrow(OpenableColumns.DISPLAY_NAME))
                }
                deliver(name, readUri())
            } else {
                val events = WdClient.conversation(app)
                val event = (0 until events.length()).map { events.getJSONObject(it) }.first { it.getLong("seq") == seq }
                require(event.getString("source") == "big" && event.getString("kind") == "attachment")
                val file = event.getJSONObject("attachment")
                val size = file.getLong("size")
                WdAttachmentRead.validateKnownSize(size)
                val bytes = WdClient.download(app, file.getString("file_id"), size, file.getString("sha256"))
                checkNotNull(resolver.openOutputStream(uri, "wt")).use { out ->
                    for (offset in bytes.indices step 8192) {
                        WdPower.requireOn(app)
                        out.write(bytes, offset, minOf(8192, bytes.size - offset))
                    }
                }
                check(readUri().contentEquals(bytes))
                "已保存并核对文件"
            }
        }
    }
}


private val imageName = Regex("""\.(png|jpe?g|webp|gif|heic|heif|avif|bmp|tiff?)$""", RegexOption.IGNORE_CASE)
internal fun Message.localDay() = if (at <= 0) "" else
    java.text.SimpleDateFormat("yyyy-MM-dd", java.util.Locale.ROOT).format(java.util.Date(at * 1000))
internal fun Message.matches(query: String, day: String, kind: String): Boolean =
    listOf(body,sourceApp,noticeTitle,noticeType,noticeState).any{it.contains(query.trim(), ignoreCase = true)} &&
    (day.isBlank() || day.trim() == localDay()) && when (kind) {
        "通知" -> notification
        "图片" -> file && imageName.containsMatchIn(body)
        "附件" -> file
        "文字" -> !notification && !file
        else -> true
    }
