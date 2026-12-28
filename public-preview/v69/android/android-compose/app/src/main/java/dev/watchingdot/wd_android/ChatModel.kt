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

internal data class Message(val seq: Long, val outgoing: Boolean, val body: String, val file: Boolean, val at: Long = 0, val notification: Boolean = false,val sourceApp:String="",val noticeTitle:String="",val noticeType:String="",val noticeState:String="",val rgba32:String="",val fileId:String="",val appLabel:String="")
internal data class Snapshot(
    val powered: Boolean = false, val paired: Boolean? = null,
    val scopes: Set<String> = emptySet(), val messages: List<Message> = emptyList(),
    val listener: String = "unknown", val post: Boolean = false, val overflow: Boolean = false,
    val pairReadFailed: Boolean = false, val historyReadFailed: Boolean = false,
    val historyLoading:Boolean=false, val olderLoading:Boolean=false, val hasOlder:Boolean=true
) {
    fun allows(scope: String) = powered && paired == true && scope in scopes
    fun masterSwitchEnabled(busy: Boolean) = !busy
    fun withHistory(previous: Snapshot, loaded: List<Message>?): Snapshot {
        if (paired != true || "events:read" !in scopes) return copy(messages=emptyList(),historyReadFailed=false)
        return copy(messages=loaded ?: if(previous.paired==true && "events:read" in previous.scopes) previous.messages else emptyList(),historyReadFailed=loaded==null)
    }
}

internal fun mergeLoadedMessages(old:List<Message>,new:List<Message>):List<Message> =
    (old+new).associateBy{it.seq}.values.sortedByDescending{it.seq}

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
    var snapshot by mutableStateOf(Snapshot(powered=WdPower.enabled(app)))
        private set
    var draft by mutableStateOf("")
    var busy by mutableStateOf(false)
        private set
    var online by mutableStateOf<Boolean?>(null)
        private set
    var error by mutableStateOf<String?>(null)
    var success by mutableStateOf<String?>(null)
    private val ids = RetryIds()
    private val picker=PickerCoordinator<Uri>()
    private var busyAutomatic=false
    private var pickerTimeout:Job?=null
    private class PickerExpired:IllegalStateException()
    private fun pickerWork()=when {
        !busy->PickerCoordinator.Work.IDLE
        busyAutomatic->PickerCoordinator.Work.AUTO
        else->PickerCoordinator.Work.USER
    }
    private fun pickerTime()=android.os.SystemClock.elapsedRealtime()
    private fun pickerDiag(phase:String)=WdSyncDiag.event("picker-"+phase)
    private var foreground: Job? = null
    private var foregroundWanted=false
    private var foregroundJoin:Job?=null

    private var refreshEpoch=0L
    @Volatile private var historyGeneration=0L
    private var historyJob:Job?=null
    private var cursor:Long?=null
    private var fullErrors=false

    private val historyCache=HistoryReadCache()
    private val historyGate=HistoryReadGate()
    private fun clearHistoryWork(purge:Boolean=false){
        WdSyncDiag.event(if(purge)"conversation-owner-scope-loss" else "conversation-owner-clear")
        historyGeneration++
        historyGate.resume()
        historyCache.clear()

        historyJob?.cancel()
        cursor=null
        fullErrors=false
        if(purge)viewModelScope.launch(Dispatchers.IO){WdClient.clearHistoryCheckpoints(app)}
    }
    private fun readControl(): Snapshot {
        val powered=WdPower.enabled(app)
        val pair=try {
            val j=JSONObject(WdClient.settings(app))
            val scopes=j.getJSONArray("scopes")
            Triple(j.getBoolean("paired"),(0 until scopes.length()).map{scopes.getString(it)}.toSet(),j.optBoolean("overflow"))
        } catch (e: CancellationException) { throw e } catch (_: Exception) { null }
        val listener=runCatching { WdNotificationAccess.state(app) }.getOrDefault("unknown")
        val post=runCatching { app.getSystemService(NotificationManager::class.java).areNotificationsEnabled() }.getOrDefault(false)
        return Snapshot(powered=powered,paired=pair?.first,scopes=pair?.second?:emptySet(),listener=listener,post=post,overflow=pair?.third?:false,pairReadFailed=pair==null)
    }
    private data class Loaded(val messages:List<Message>,val errors:Int,val first:Long?,val more:Boolean)
    private fun readMessages(recent:Int,before:Long?=null,checkpoint:()->Unit={}): Loaded {
            val result=WdClient.readConversation(app,recent+1,checkpoint,historyCache,before)
            val events=result.rows
            var errors=result.errors
            val localLabels=mutableMapOf<String,String>()
            val start=if(events.length()>recent)1 else 0
            val messages=(events.length() - 1 downTo start).mapNotNull { i ->
                checkpoint()
                try {
                val e = events.getJSONObject(i)
                val kind = e.optString("kind")
                if(e.optString("id").startsWith("wdack."))return@mapNotNull null
                if(e.optString("id").startsWith("wdnotice.") && e.optString("source")=="big"){
                    val notice=runCatching { JSONObject(e.getString("body").removePrefix("WDN1 ")) }.getOrNull()?:return@mapNotNull null
                    return@mapNotNull Message(e.getLong("seq"),false,notice.optString("body"),false,notice.optLong("issued",e.optLong("at")),true,sourceApp="Big",appLabel="Big",noticeTitle=notice.optString("title"),noticeType=bigNoticeType(notice.optString("kind")),noticeState=when(notice.optString("op")){"begin"->"发布";"update"->"更新";"cancel"->"移除";else->""})
                }
                if (kind !in setOf("text", "message", "attachment", "notification")) return@mapNotNull null
                val file = kind == "attachment"
                Message(e.getLong("seq"), e.optString("source") != "big",
                    if (file) e.getJSONObject("attachment").getString("name") else e.optString("body"), file, e.optLong("publishedAt",e.optLong("at")), kind == "notification",
                    e.optString("app"),e.optString("title"),e.optString("notificationType").ifBlank{if(kind=="notification")"未知" else ""},
                    when(e.optJSONObject("capture")?.optString("state")){"posted"->"发布";"updated"->"更新";"removed"->"移除";else->""},
                    e.optJSONObject("capture")?.optString("rgba32").orEmpty(),if(file)e.optJSONObject("attachment")?.optString("file_id").orEmpty() else "",(e.optJSONObject("capture")?.opt("appLabel") as? String).orEmpty().takeIf{it.isNotBlank()&&it!=e.optString("app")} ?: (if(kind=="notification"&&e.optString("source")!="big"&&e.optString("app").isNotBlank())localLabels.getOrPut(e.optString("app")){NativeCapture.appLabel(app,e.optString("app")).orEmpty()} else ""))
                }catch(e:CancellationException){throw e}catch(_:Exception){errors++;null}
            }
            return Loaded(messages,errors,events.optJSONObject(start)?.getLong("seq"),start==1)
    }
    fun loadOlder(){
        val before=cursor?:return
        if(!foregroundWanted || !snapshot.hasOlder || !snapshot.allows("events:read") || historyJob?.isCompleted==false)return
        val generation=historyGeneration
        snapshot=snapshot.copy(olderLoading=true)
        historyJob=viewModelScope.launch {
            try {
                val page=withContext(Dispatchers.IO){
                    val ctx=kotlin.coroutines.coroutineContext
                    readMessages(80,before){historyGate.checkpoint{ctx.ensureActive()}}
                }
                if(generation==historyGeneration && snapshot.allows("events:read")){
                    if(page.first!=null)cursor=page.first
                    fullErrors=page.errors>0
                    snapshot=snapshot.copy(messages=mergeLoadedMessages(page.messages,snapshot.messages),
                        hasOlder=page.more,historyReadFailed=fullErrors)
                }
            }catch(e:CancellationException){throw e}
            catch(_:Exception){fullErrors=true;snapshot=snapshot.copy(historyReadFailed=true)}
            finally{snapshot=snapshot.copy(olderLoading=false)}
        }
    }
    private suspend fun refreshSnapshot(): Snapshot {
        val epoch=++refreshEpoch
        val previous=snapshot
        val control=withContext(Dispatchers.IO){ readControl() }
        if(epoch!=refreshEpoch)return snapshot
        val allowed=control.paired==true && "events:read" in control.scopes
        if(!allowed){
            clearHistoryWork(purge=previous.paired==true&&"events:read" in previous.scopes && control.paired!=null)
            snapshot=control.withHistory(previous,emptyList())
            return snapshot
        }
        snapshot=control.withHistory(snapshot,snapshot.messages).copy(hasOlder=snapshot.hasOlder,olderLoading=snapshot.olderLoading)
        val readGeneration=historyGeneration
        val recent=withContext(Dispatchers.IO){
            try { WdMessagingService.reconcile(app) } catch(e:CancellationException){throw e}catch(_:Exception){}
            try{
                val context=kotlin.coroutines.coroutineContext
                readMessages(200){context.ensureActive();if(readGeneration!=historyGeneration)throw CancellationException("history generation changed")}
            }catch(e:CancellationException){throw e}catch(_:Exception){null}
        }
        if(epoch==refreshEpoch){
            val prior=snapshot.messages
            val latest=recent?.messages
            // Already ordered current prefix: preserve the existing list and avoid full-history recomposition.
            val updated=if(latest==null || latest.size<=prior.size && latest.indices.all{latest[it]==prior[it]})prior else mergeLoadedMessages(prior,latest)
            val initial=cursor==null
            if(initial)cursor=recent?.first
            snapshot=control.copy(messages=updated,olderLoading=snapshot.olderLoading,
                hasOlder=if(initial)recent?.more==true else snapshot.hasOlder,
                historyReadFailed=fullErrors||recent==null||recent.errors>0)

        }
        return snapshot
    }

    fun resume() {
        WdSyncDiag.event("conversation-owner-visible")
        foregroundWanted=true
        if(!picker.outstanding&&!busy)historyGate.resume()
        val previous=foreground
        if(previous?.isCompleted==false){
            if(previous.isActive || foregroundJoin?.isActive==true)return
            foregroundJoin=viewModelScope.launch {
                previous.join()
                if(foregroundWanted)startForeground()
            }
            return
        }
        startForeground()
    }
    private fun startForeground(){
        if(!foregroundWanted||foreground?.isCompleted==false)return
        foreground = viewModelScope.launch {
            while(isActive && (busy||picker.outstanding))delay(250)
            try {
                val loaded=refreshSnapshot(); if(loaded.powered && loaded.paired==true) withContext(Dispatchers.IO){WdClient.schedule(app)}
            } catch (e: CancellationException) { throw e }
            catch (_: Exception) { error = "无法读取本机状态，请重试。" }
            while (isActive) {
                if (busy || picker.outstanding) { delay(750); continue }
                if (snapshot.paired == null) {
                    delay(8000)
                    try { refreshSnapshot() }
                    catch (e: CancellationException) { throw e }
                    catch (_: Exception) { continue }
                }
                if (snapshot.allows("events:read")) pull(true)
                delay(if (online == false) 25_000 else 8_000)
            }
        }
    }
    fun pause(){
        foregroundWanted=false
        foregroundJoin?.cancel();foregroundJoin=null
        foreground?.cancel()
        if(picker.outstanding){WdSyncDiag.event("conversation-owner-picker-pause");historyGate.pause();return}
        WdSyncDiag.event("conversation-owner-background")
        historyGeneration++
        historyJob?.cancel()
        // Do not drop the Job until it has completed; subsequent resume may not
        // launch a second reader against a still-winding-down old one. Already
        // authenticated sealed checkpoints remain available for the next reader.
        historyGate.resume();historyCache.clear()
    }
    override fun onCleared(){foregroundWanted=false;foregroundJoin?.cancel();clearHistoryWork();super.onCleared()}

    private fun act(automatic: Boolean = false, powered: Boolean = true, accepted: () -> Unit = {},
                    operation: () -> String?) {
        if (busy || automatic && picker.outstanding) return
        busy = true
        busyAutomatic=automatic
        refreshEpoch++ // invalidate a previously started status/history read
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
                        is PickerExpired -> "文件操作已过期，请重新选择。"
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
                try { refreshSnapshot() }
                catch (e: CancellationException) { throw e }
                catch (_: Exception) { error = "无法读取本机状态，保留上次记录。" }
                finally {
                    busy = false
                    busyAutomatic=false
                    if(viewModelScope.isActive) handlePicker(picker.take(pickerTime(),pickerWork()))
                    if(!picker.outstanding && !busy)historyGate.resume()
                }
            }
        }
    }
    fun pull(automatic: Boolean = false) = act(automatic) {
        WdClient.pullOnly(app)
        if (automatic) null else "已刷新"
    }
    fun enrollmentInfo():String = WdClient.enrollmentInfo(app)
    fun pair(endpoint:String,pin:String) = act {
        if (!JSONObject(WdClient.settings(app)).getBoolean("paired")) WdClient.login(app, endpoint, pin)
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
    fun beginPicker(seq:Long?):Boolean {
        val scope=if(seq==null)"file:write" else "file:read"
        if(!snapshot.allows(scope)){
            pickerDiag("scope-denied")
            error="当前配对没有此项权限。"
            return false
        }
        val accepted=picker.begin(WdPower.ticket(app),seq,pickerTime(),pickerWork())
        if(!accepted)error="当前有文件选择或手动操作，请结束后再试。"
        if(accepted)historyGate.pause()
        pickerDiag(if(accepted)"began" else "begin-rejected")
        return accepted
    }
    fun picked(uri:Uri?) {
        handlePicker(picker.result(uri,pickerTime(),pickerWork()))
    }
    private fun handlePicker(decision:PickerCoordinator.Decision<Uri>){
        when(decision){
            PickerCoordinator.Decision.Ignored->return
            PickerCoordinator.Decision.Cancelled->{pickerTimeout?.cancel();historyGate.resume();pickerDiag("cancelled");return}
            PickerCoordinator.Decision.Expired->{pickerTimeout?.cancel();historyGate.resume();pickerDiag("expired");success=null;error="文件操作已过期，请重新选择。";return}
            PickerCoordinator.Decision.Conflict->{pickerTimeout?.cancel();historyGate.resume();pickerDiag("manual-conflict");success=null;error="正在进行其他手动操作，请重新选择文件。";return}
            PickerCoordinator.Decision.Queued->{
                pickerDiag("waiting-auto")
                success="文件已选，等待当前刷新结束"
                pickerTimeout?.cancel()
                pickerTimeout=viewModelScope.launch {
                    delay(picker.pendingDelay(pickerTime())?:return@launch)
                    handlePicker(picker.take(pickerTime(),pickerWork()))
                }
                return
            }
            is PickerCoordinator.Decision.Ready->{pickerTimeout?.cancel();performPicked(decision.selection)}
        }
    }
    private fun performPicked(choice:PickerCoordinator.Selection<Uri>) {
        val uri=choice.value
        val ticket=choice.ticket.power
        val seq=choice.ticket.seq
        pickerDiag("ready")
        act {
            if(!choice.valid(pickerTime()))throw PickerExpired()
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
                val event = WdClient.findAttachment(app,seq)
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
    listOf(body,sourceApp,appLabel,noticeTitle,noticeType,noticeState).any{it.contains(query.trim(), ignoreCase = true)} &&
    (day.isBlank() || day.trim() == localDay()) && when (kind) {
        "通知" -> notification
        "图片" -> file && imageName.containsMatchIn(body)
        "附件" -> file
        "文字" -> !notification && !file
        else -> true
    }

internal fun bigNoticeType(kind:String):String=when(kind){
    "short","long","result","alert","open"->"普通通知"
    "picture"->"图片通知"
    "chat"->"聊天消息"
    "status"->"常驻通知"
    "progress","busy"->"进度通知"
    "live","qa"->"Live Update"
    else->"未知"
}
internal data class HistoryFilter(
    val query:String="",val fromDay:String="",val throughDay:String="",val kind:String="全部",
    val source:String="",val phase:String="",val classification:String="",val extension:String="",val direction:String=""
){
    fun accepts(message:Message):Boolean {
        if(!message.matches(query,"",kind))return false
        if(direction.isNotBlank()&&(direction=="发出")!=message.outgoing)return false
        if(extension.isNotBlank()&&(!message.file||!message.body.endsWith("."+extension.trim().removePrefix("."),ignoreCase=true)))return false
        val day=message.localDay()
        if(fromDay.isNotBlank()&&(day.isBlank()||day<fromDay.trim()))return false
        if(throughDay.isNotBlank()&&(day.isBlank()||day>throughDay.trim()))return false
        if(kind=="通知"){
            if(source.isNotBlank()&&!listOf(message.sourceApp,message.appLabel).any{it.contains(source.trim(),ignoreCase=true)})return false
            if(phase.isNotBlank()&&message.noticeState!=phase)return false
            if(classification.isNotBlank()&&message.noticeType!=classification)return false
        }
        return true
    }
}
