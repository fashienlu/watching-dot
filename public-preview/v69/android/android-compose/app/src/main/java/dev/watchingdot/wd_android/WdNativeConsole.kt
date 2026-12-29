package dev.watchingdot.wd_android
import androidx.compose.foundation.verticalScroll
import android.content.Context
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import android.provider.OpenableColumns
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.Alignment
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.animation.expandVertically
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.Image
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.*
import kotlinx.coroutines.*
import org.json.JSONArray
import org.json.JSONObject

private fun JSONArray?.objects()=if(this==null) emptyList() else (0 until length()).mapNotNull{optJSONObject(it)}
private fun JSONArray?.strings()=if(this==null) emptyList() else (0 until length()).map{optString(it)}.filter{it.isNotBlank()}
private val labels=mapOf("webdav" to "WebDAV","receiver" to "Flip2 推送","obs-camera" to "中兴监控","obs-desktop" to "桌面录屏","codex-proxy" to "Codex Proxy")
private val metricLabels=mapOf("cpu" to "CPU %","memMiB" to "内存 MiB","gpu" to "GPU %","vramMiB" to "显存 MiB")
private val actionLabels=mapOf("start" to "启动","stop" to "关闭","restart" to "重启")
private class ConsoleUiState {
    var status by mutableStateOf<JSONObject?>(null)
    var current by mutableStateOf<JSONObject?>(null)
    var history by mutableStateOf<JSONObject?>(null)
    var release by mutableStateOf<JSONObject?>(null)
    var detail by mutableStateOf<Map<String,JSONObject>>(emptyMap())
    var problem by mutableStateOf("")
    var result by mutableStateOf("")
    var busy by mutableStateOf(false)
    var servicePending by mutableStateOf<Map<String,String>>(emptyMap())
    var serviceFailures by mutableStateOf<Map<String,String>>(emptyMap())
    var metric by mutableStateOf("cpu")
    var minutes by mutableIntStateOf(15)
    var threshold by mutableFloatStateOf(3f)
    var showNotes by mutableStateOf(false)
    var registerPath by mutableStateOf("")
    var browsingId by mutableStateOf("")
    var browsingParts by mutableStateOf<List<String>>(emptyList())
    var browsing by mutableStateOf<JSONObject?>(null)
    var deviceId by mutableStateOf("")
    var deviceRoots by mutableStateOf<List<String>>(emptyList())
    var deviceRoot by mutableStateOf("")
    var deviceParts by mutableStateOf<List<String>>(emptyList())
    var deviceFolder by mutableStateOf<JSONObject?>(null)
    var downloadPath by mutableStateOf("")
    var expectedBytes by mutableStateOf<Long?>(null)
    var uploadBase by mutableStateOf("")
    var keyRename by mutableStateOf<Map<String,String>>(emptyMap())
    var selectedKeys by mutableStateOf<Set<String>>(emptySet())
    var selectedModels by mutableStateOf<Set<String>>(emptySet())
    var quotaPeriod by mutableIntStateOf(24)
    var quotaMetric by mutableStateOf("totalTokens")
    var virtualApp by mutableStateOf("Calculator")
    var virtualTracked by mutableStateOf(false)
    var virtualStatus by mutableStateOf("尚未开启虚拟屏")
    var virtualFrame by mutableStateOf<android.graphics.Bitmap?>(null)
    fun clear(){status=null;current=null;history=null;release=null;detail=emptyMap()}
}
private suspend fun request(c:Context,method:String,path:String,fields:Map<String,String> = emptyMap()):JSONObject =
    withContext(Dispatchers.IO){WdClient.console(c,method,path,fields)}
private fun errorText(e:Exception)=if(e is WdClient.TransportError) "Big 拒绝或未确认（HTTP ${e.code}），写操作不会自动重试。" else "无法确认 Big 返回；请检查私网连接及授权。"
private suspend fun refresh(c:Context,m:ConsoleUiState){
    try{m.status=request(c,"GET","/api/status");m.problem=""}
    catch(e:CancellationException){throw e}catch(e:Exception){m.status=null;m.problem=errorText(e);return}
    try{m.current=request(c,"GET","/api/resources/current")}catch(e:CancellationException){throw e}catch(_:Exception){m.current=null}
}
private suspend fun readDetail(c:Context,m:ConsoleUiState,id:String){
    val path=when(id){
        "webdav"->"/api/webdav/mounts";"receiver"->"/api/wd/v1/admin/windows-banners"
        "obs-camera"->"/api/services/obs-camera/native/status";"obs-desktop"->"/api/services/obs-desktop/live/status"
        "codex-proxy"->"/api/codex-proxy/admin";"archive"->"/api/services/obs-camera/native/archive";else->return
    }
    try{m.detail=m.detail+ (id to request(c,"GET",path));m.problem=""}
    catch(e:CancellationException){throw e}catch(e:Exception){m.detail=m.detail-id;m.problem=errorText(e)}
}
private suspend fun runService(c:Context,m:ConsoleUiState,id:String,action:String){
    val fresh=request(c,"GET","/api/status");m.status=fresh
    check(WdConsolePolicy.actionAllowed(fresh,id,action,System.currentTimeMillis()))
    val row=fresh.optJSONArray("services").objects().first{it.optString("id")==id}
    if(id=="obs-camera"&&row.optString("mode")=="zte-native"){
        val state=request(c,"GET","/api/services/obs-camera/native/status");check(WdConsolePolicy.mediaAllowed(action,state,true))
        val x=request(c,"POST","/api/services/obs-camera/native/control",mapOf("action" to action));check(x.optBoolean("accepted"))
        m.result="已提交给中兴手机；需实际状态回执，不视为已完成。";return
    }
    val ticket=request(c,"POST","/api/services/$id/action",mapOf("action" to action))
    check(ticket.optString("id")==id&&ticket.optString("action")==action&&ticket.optLong("at")>0)
    val until=android.os.SystemClock.elapsedRealtime()+300000
    while(android.os.SystemClock.elapsedRealtime()<until){
        delay(1100);val state=request(c,"GET","/api/status");m.status=state
        val decision=WdConsolePolicy.receiptOutcome(state,id,action,ticket.optLong("at"))
        when(decision.kind){
            WdConsolePolicy.ReceiptKind.PENDING->continue
            WdConsolePolicy.ReceiptKind.MISMATCH->{m.serviceFailures=m.serviceFailures+(id to "操作回执不匹配；未自动重试。");return}
            WdConsolePolicy.ReceiptKind.DONE->{m.result="Big 已确认${actionLabels[action]}";return}
            WdConsolePolicy.ReceiptKind.ERROR->{val actual=state.optJSONArray("services").objects().firstOrNull{it.optString("id")==id};m.serviceFailures=m.serviceFailures+(id to listOfNotNull(actionLabels[action].orEmpty()+"未成功",decision.operation?.optString("message")?.takeIf{it.isNotBlank()},actual?.optString("detail")?.takeIf{it.isNotBlank()}?:actual?.optString("label")?.takeIf{it.isNotBlank()}).joinToString(" · "));return}
        }
    }
    m.serviceFailures=m.serviceFailures+(id to "操作反馈超时；已重新读取服务状态，未自动重试。")
}
private fun number(o:JSONObject?,k:String):String{
    val d=o?.optDouble(k,Double.NaN)?:Double.NaN
    return if(d.isFinite()&&d>=0)String.format(java.util.Locale.ROOT,"%.1f",d) else "未采到"
}
private fun serviceMetric(o:JSONObject?,id:String,k:String):String{
    if(o==null||System.currentTimeMillis()-o.optLong("at")>30000||o.optLong("at")-System.currentTimeMillis()>5000)return "未采到"
    val processes=o.optJSONObject("processes")?:return "未采到"
    val keys=when(id){"webdav"->listOf("webdav-c:main","webdav-d:main");"receiver"->listOf("wd-shared:main");"obs-camera"->listOf("relay:main");"obs-desktop"->listOf("obs-desktop:main")+processes.keys().asSequence().filter{it.matches(Regex("obs-desktop:mux[1-4]"))}.toList();else->listOf("$id:main")}
    val values=keys.map{processes.optJSONObject(it)?.optDouble(k,Double.NaN)?:Double.NaN}
    if(values.any{!it.isFinite()||it<0})return "未采到"
    val x=if(k=="gpu"||k=="vramMiB")values.maxOrNull()?:return "未采到" else values.sum()
    return String.format(java.util.Locale.ROOT,"%.1f",x)
}
@OptIn(ExperimentalMaterial3Api::class)
@Composable internal fun WdNativeConsole(state:Snapshot,tools:Boolean,inset:Dp,refreshSignal:Int,chat:()->Unit){
    val c=LocalContext.current.applicationContext; val m=remember{ConsoleUiState()};val scope=rememberCoroutineScope()
    var confirm by remember { mutableStateOf<Pair<String,suspend ()->Unit>?>(null) }
    var serviceConfirm by remember{mutableStateOf<Pair<String,String>?>(null)}
    var media by remember { mutableStateOf<WdMediaSelection?>(null) }
    if(state.allows("events:read")&&!tools)media?.let{NativeMediaDialog(it){media=null}}
    LaunchedEffect(state.allows("events:read"),tools){if(!state.allows("events:read")||tools)media=null}
    fun execute(label:String,block:suspend ()->Unit){
        if(m.busy)return
        m.busy=true;m.problem="";m.result=""
        scope.launch{try{block()}catch(e:CancellationException){throw e}catch(e:Exception){m.problem=errorText(e)}finally{m.busy=false}}
    }
    fun mutation(label:String,block:suspend ()->Unit){confirm=label to block}
    fun serviceBusy(id:String)=m.servicePending.keys.any{WdConsolePolicy.conflicts(id,it)}
    fun serviceMutation(id:String,a:String){serviceConfirm=id to a}
    fun executeService(id:String,a:String){
        if(serviceBusy(id))return
        m.servicePending=m.servicePending+(id to a);m.serviceFailures=m.serviceFailures-id
        scope.launch{try{runService(c,m,id,a);refresh(c,m)}catch(e:CancellationException){throw e}catch(e:Exception){m.serviceFailures=m.serviceFailures+(id to errorText(e))}finally{m.servicePending=m.servicePending-id}}
    }
    val provider=(c as? WdApp)?.directProvider
    val link=LocalDirectConnection.current
    var received by remember{mutableStateOf<Pair<IncomingDocument,java.io.File>?>(null)}
    var directWork by remember{mutableStateOf<Job?>(null)}
    fun directSelection(uris:List<android.net.Uri>,tree:Boolean){
        if(uris.isEmpty() || link==null || !tools || !state.allows("file:write"))return
        execute("检查文件"){
            directWork=currentCoroutineContext()[Job]
            m.result="正在校验所选文件"
            val file=prepareDirect(c,uris,tree)
            m.result=""
            mutation("向 Big 直传 "+file.count+" 项（"+file.size+" B）"){
                directWork=currentCoroutineContext()[Job]
                m.result="等待 Big 确认并传输"
                val sent=link.uploadDocument(file)
                m.result="Big 已确认，本次传输 $sent B · "+provider?.route.orEmpty()
            }
        }
    }
    val chooseDirect=rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()){directSelection(it,false)}
    val chooseTree=rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()){uri->
        if(uri!=null)directSelection(listOf(uri),true)
    }
    val exportDirect=rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")){uri->
        val source=received
        if(uri!=null && uri.scheme=="content" && source!=null)execute("另存直传文件"){
            withContext(Dispatchers.IO){
                source.second.inputStream().use{input->
                    checkNotNull(c.contentResolver.openOutputStream(uri,"wt")).use{out->
                        check(input.copyTo(out)==source.first.size)
                    }
                }
            }
            received=null
            m.result="文件已另存"
        }
    }
    val saveFile=rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")){uri->
        val path=m.downloadPath;val expected=m.expectedBytes
        m.downloadPath="";m.expectedBytes=null
        if(uri!=null&&path.isNotBlank())execute("下载文件"){val n=withContext(Dispatchers.IO){WdClient.consoleFile(c,path,uri,false,expected)};m.result="已保存 ${n} B"}
    }
    val chooseUpload=rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()){uri->
        val base=m.uploadBase;m.uploadBase=""
        if(uri!=null&&base.isNotBlank())execute("上传设备文件"){
            val name=withContext(Dispatchers.IO){c.contentResolver.query(uri,arrayOf(OpenableColumns.DISPLAY_NAME),null,null,null)?.use{check(it.moveToFirst());it.getString(0)}}?:error("filename")
            check(WdConsolePolicy.safeSegment(name))
            val path=base.replace("/list?","/upload?")+"&name="+java.net.URLEncoder.encode(name,"UTF-8")+"&overwrite=0"
            val n=withContext(Dispatchers.IO){WdClient.consoleFile(c,path,uri,true)};m.result="设备上传已确认 ${n} B"
        }
    }
    fun download(path:String,name:String,expected:Long?=null){if(WdConsolePolicy.fileRoute(path,false)&&WdConsolePolicy.safeSegment(name)){m.downloadPath=path;m.expectedBytes=expected;saveFile.launch(name)}}
    suspend fun loadDeviceFolder(parts:List<String>){
        val r=request(c,"GET",WdConsolePolicy.deviceList(m.deviceId,m.deviceRoot,parts))
        check(r.optJSONArray("entries")!=null);m.deviceParts=parts;m.deviceFolder=r
    }

    serviceConfirm?.let{(id,a)->AlertDialog(onDismissRequest={serviceConfirm=null},title={Text(actionLabels[a].orEmpty()+" "+id)},text={Text("未确认时不会自动重试。")},confirmButton={TextButton(onClick={serviceConfirm=null;executeService(id,a)}){Text("确认")}},dismissButton={TextButton(onClick={serviceConfirm=null}){Text("取消")}})}
    confirm?.let { (title,block)->AlertDialog(onDismissRequest={confirm=null},title={Text(title)},text={Text("将通过 Big 的现有授权接口执行；未确认时不会自动重试。")},confirmButton={TextButton(onClick={confirm=null;execute(title,block)}){Text("确认")}},dismissButton={TextButton(onClick={confirm=null}){Text("取消")}}) }
    if(m.browsingId.isNotBlank()) {
        val folder=m.browsing
        fun load(parts:List<String>){execute("读取目录"){val suffix=if(parts.isEmpty())"" else "?relative="+java.net.URLEncoder.encode(parts.joinToString("/"),"UTF-8");val r=request(c,"GET","/api/webdav/mounts/"+m.browsingId+"/contents"+suffix);check(r.optString("id")==m.browsingId&&r.optString("relative")==parts.joinToString("/"));m.browsingParts=parts;m.browsing=r}}
        AlertDialog(onDismissRequest={m.browsingId="";m.browsing=null},title={Text("WebDAV · "+m.browsingParts.joinToString("/"))},
            text={Column{if(m.browsingParts.isNotEmpty())TextButton(onClick={load(m.browsingParts.dropLast(1))}){Text("返回上级")}
                LazyColumn(Modifier.heightIn(max=400.dp)){items(folder?.optJSONArray("entries").objects()){e->
                    val name=e.optString("name"); val valid=name.isNotBlank()&&name!="."&&name!=".."&&!name.contains('/')&&!name.contains('\\')
                    if(e.optBoolean("directory"))TextButton(enabled=valid&&!m.busy,onClick={load(m.browsingParts+name)}){Text("目录 · "+name)}
                    else TextButton(enabled=valid&&!m.busy,onClick={
                        val relative=(m.browsingParts+name).joinToString("/")
                        val path="/api/webdav/mounts/"+m.browsingId+"/download?relative="+java.net.URLEncoder.encode(relative,"UTF-8")
                        download(path,name,e.optLong("bytes",-1).takeIf{it>=0})
                    }){Text("下载 · "+name+" · "+e.optLong("bytes")+" B")}
                }}
            }},confirmButton={TextButton(onClick={m.browsingId="";m.browsing=null}){Text("关闭")}})
    }
    if(m.deviceId.isNotBlank()){
        AlertDialog(onDismissRequest={m.deviceId="";m.deviceFolder=null},title={Text("设备文件 · "+m.deviceRoot+" / "+m.deviceParts.joinToString("/"))},
            text={Column{
                Row(horizontalArrangement=Arrangement.spacedBy(5.dp)){for(r in m.deviceRoots)TextButton(enabled=!m.busy,onClick={m.deviceRoot=r;execute("打开设备目录"){loadDeviceFolder(emptyList())}}){Text(when(r){"Download"->"下载";"Documents"->"文档";else->"图片"})}}
                if(m.deviceRoot.isNotBlank()){
                    Row{TextButton(enabled=m.deviceParts.isNotEmpty()&&!m.busy,onClick={execute("返回上级"){loadDeviceFolder(m.deviceParts.dropLast(1))}}){Text("返回上级")}
                    TextButton(enabled=!m.busy,onClick={m.uploadBase=WdConsolePolicy.deviceList(m.deviceId,m.deviceRoot,m.deviceParts);chooseUpload.launch(arrayOf("*/*"))}){Text("上传文件")}}
                    LazyColumn(Modifier.heightIn(max=360.dp)){items(m.deviceFolder?.optJSONArray("entries").objects()){e->
                        val name=e.optString("name");val valid=WdConsolePolicy.safeSegment(name)
                        TextButton(enabled=valid&&!m.busy,onClick={if(e.optBoolean("directory"))execute("打开文件夹"){loadDeviceFolder(m.deviceParts+name)}
                            else download(WdConsolePolicy.deviceList(m.deviceId,m.deviceRoot,m.deviceParts).replace("/list?","/download?")+"&name="+java.net.URLEncoder.encode(name,"UTF-8"),name)}){
                            Text((if(e.optBoolean("directory"))"目录 · " else "下载 · ")+name)
                        }
                    }}
                }
            }},confirmButton={TextButton(onClick={m.deviceId="";m.deviceFolder=null}){Text("关闭")}})
    }
    LaunchedEffect(m.virtualTracked,tools,state.powered){
        if(!m.virtualTracked||!tools||!state.powered)return@LaunchedEffect
        val started=android.os.SystemClock.elapsedRealtime()
        var last=""
        try{
            while(m.virtualTracked&&isActive){
                val q=request(c,"GET","/api/flip/virtual/state")
                when(q.optString("state")){
                    "inactive"->{m.virtualTracked=false;m.virtualStatus="虚拟屏会话已结束";m.virtualFrame=null}
                    "starting"->{m.virtualStatus="等待虚拟屏";if(android.os.SystemClock.elapsedRealtime()-started>95000)error("timeout")}
                    "live"->{val tick=q.optLong("tick",-1);val seq=q.optLong("sequence",-1);check(tick>=0&&seq>=0)
                        if(last!="$tick:$seq"){m.virtualFrame=withContext(Dispatchers.IO){WdClient.consoleVirtualFrame(c,tick,seq)};last="$tick:$seq"}
                        m.virtualStatus="虚拟屏已连接"}
                    else->error("invalid status")
                }
                delay(1600)
            }
        }catch(e:CancellationException){throw e}catch(_:Exception){m.virtualStatus="虚拟屏未确认；请关闭本次会话再核对，不转主屏"}
    }
    DisposableEffect(tools){onDispose{
        // Never auto-start or capture on entry; only end a session that this UI started.
        if(m.virtualTracked){m.virtualTracked=false;m.virtualFrame=null
            CoroutineScope(Dispatchers.IO).launch{runCatching{WdClient.console(c,"POST","/api/flip/virtual/close")}}
        }
    }}
    LaunchedEffect(state.paired,state.powered,tools){
        if(!state.allows("events:read")){m.clear();return@LaunchedEffect}
        if(tools)return@LaunchedEffect
        while(true){if(!m.busy)refresh(c,m);delay(10000)}
    }
    LaunchedEffect(refreshSignal){if(refreshSignal>0 && state.allows("events:read") && !tools && !m.busy)refresh(c,m)}
    LaunchedEffect(state.powered,state.paired,m.metric,m.minutes,tools){
        if(!state.allows("events:read")||tools)return@LaunchedEffect
        m.history=null
        val metric=m.metric
        val minutes=m.minutes
        while(isActive){
            if(!m.busy){
                try{
                    val next=request(c,"GET","/api/resources/history?metric=$metric&minutes=$minutes")
                    check(next.optString("metric")==metric && next.optInt("minutes")==minutes)
                    m.history=next
                }catch(e:CancellationException){throw e}catch(_:Exception){m.history=null}
            }
            delay(10000)
        }
    }
    LaunchedEffect(state.powered,state.paired,tools){
        if(!state.allows("events:read")||tools)return@LaunchedEffect
        try{m.release=request(c,"GET","/api/release")}catch(e:CancellationException){throw e}catch(_:Exception){m.release=null}
    }
    if(!state.allows("events:read")){
        Box(Modifier.fillMaxSize().padding(22.dp)){Text("请先开启 WD 并完成 Big 配对。控制台使用已有受信手机授权，不开放额外入口。")}
        return
    }
    val store=remember(c){c.getSharedPreferences("wd.navigation.v1",0)}
    var order by remember{mutableStateOf(store.getString("order","").orEmpty().split(",").filter{it.isNotEmpty()}.distinct())}
    var pins by remember{mutableStateOf(store.getStringSet("pins",emptySet()).orEmpty().toSet())}
    var detail by androidx.compose.runtime.saveable.rememberSaveable(tools){mutableStateOf<String?>(null)}
    androidx.activity.compose.BackHandler(!tools && detail!=null){detail=null}
    val catalog=(listOf("webdav","chat")+WdConsolePolicy.mainIds).distinct()
    val sorted=(order.filter{it in catalog}+catalog).distinct().sortedByDescending{it in pins}
    fun arrange(id:String,step:Int){
        if(step==0)pins=if(id in pins)pins-id else pins+id
        else {
            val i=sorted.indexOf(id)
            val next=sorted.getOrNull(i+step)?:return
            if((next in pins)!=(id in pins))return
            order=sorted.toMutableList().apply{removeAt(i);add(i+step,id)}
        }
        store.edit().putString("order",order.joinToString(",")).putStringSet("pins",pins).apply()
    }
    @Composable fun controls(id:String){
        Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween){
            TextButton(onClick={arrange(id,0)}){Text(if(id in pins)"取消置顶" else "置顶")}
            listOf(-1,1).forEach{step->
                val neighbor=sorted.getOrNull(sorted.indexOf(id)+step)
                TextButton(enabled=neighbor!=null && (neighbor in pins)==(id in pins),onClick={arrange(id,step)}){
                    Text(if(step<0)"上移" else "下移")
                }
            }
        }
    }
    fun visitService(id:String?) {
        if(id=="chat"){chat();return}
        if(id!=null && id !in catalog)return
        detail=id
        if(id!=null)execute("读取专用功能"){readDetail(c,m,id)}
    }
    val drawer=rememberDrawerState(DrawerValue.Closed)
    fun chooseService(id:String?) {
        scope.launch { drawer.close() }
        visitService(id)
    }
    @Composable fun serviceContent(){
    key(detail){
    LazyVerticalGrid(columns=GridCells.Fixed(if(androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp>=720)2 else 1),modifier=Modifier.fillMaxSize(),contentPadding=PaddingValues(start=16.dp,end=16.dp,top=4.dp,bottom=inset+12.dp),verticalArrangement=Arrangement.spacedBy(12.dp),horizontalArrangement=Arrangement.spacedBy(12.dp)){
        if(!tools)item(span={GridItemSpan(maxLineSpan)}){ TextButton(onClick={scope.launch{drawer.open()}},modifier=Modifier.heightIn(min=48.dp)){Text("☰  服务列表")} }
        item(span={GridItemSpan(maxLineSpan)}){
            if(m.problem.isNotBlank())Text(m.problem,color=MaterialTheme.colorScheme.error)
            if(m.result.isNotBlank())Text(m.result,color=MaterialTheme.colorScheme.primary)
            if(m.busy)LinearProgressIndicator(Modifier.fillMaxWidth())
        }
        if(tools){
            item(span={GridItemSpan(maxLineSpan)}){Text("按需检查设备，不自动取画面，也不接管主屏。",fontSize=13.sp,color=MaterialTheme.colorScheme.onSurfaceVariant)}
            item(span={GridItemSpan(maxLineSpan)}){WdClipboardPanel(state)}
            if(directFixtureEnabled)item(span={GridItemSpan(maxLineSpan)}){
                Column(verticalArrangement=Arrangement.spacedBy(8.dp)){
                if(link==null)CompactConsoleButton("配对 Big 直传（测试）",!m.busy && state.allows("events:read") &&
                    (state.allows("file:read") || state.allows("file:write")),{
                    execute("核对直传设备"){
                        directWork=currentCoroutineContext()[Job]
                        val current=provider?:EnrolledProvider.install(c as WdApp)
                        current.register{receipt->
                            m.result="请在 Windows 核对设备、绑定指纹与申请号，确认一致后批准。\n"+
                                receipt.device+"\n"+receipt.binding+"\n"+receipt.nonce
                        }
                        m.result="直传设备已确认 · "+current.route
                    }
                })
                if(provider!=null)CompactConsoleButton("停止并撤销直传",true,{
                    directWork?.cancel()
                    scope.launch{
                        m.result="正在撤销直传"
                        m.result=if(runCatching{provider.revoke()}.getOrDefault(false))"直传已撤销"
                            else "本机直传已停止，远端撤销未确认，请在 Windows 检查"
                    }
                })
                if(link!=null)CompactConsoleButton("向 Big 直传文件（可多选）",state.allows("file:write")&&!m.busy,{chooseDirect.launch(arrayOf("*/*"))})
                if(link!=null)CompactConsoleButton("向 Big 直传目录",state.allows("file:write")&&!m.busy,{chooseTree.launch(null)})
                received?.let{saved->CompactConsoleButton("另存 "+saved.first.name,!m.busy,{exportDirect.launch(saved.first.name)})}
                if(link!=null)CompactConsoleButton("接收 Big 文件",state.allows("file:read")&&!m.busy,{
                    execute("检查待接收文件"){
                        val file=withContext(Dispatchers.IO){link.nextIncoming()}
                        if(file==null){m.result="暂无待接收文件"}else{
                            file.manifest()
                            mutation("接收 "+file.name+"（"+file.size+" B）"){
                                directWork=currentCoroutineContext()[Job]
                                m.result="等待 Big 确认并传输"
                                received=file to link.receiveDocument(c,file)
                                m.result="已校验并保存到应用内 · "+provider?.route.orEmpty()
                            }
                        }
                    }
                })
                if(link!=null)CompactConsoleButton("查看直传申请",state.allows("events:read")&&!m.busy,{
                    execute("文件直传"){
                        val list=withContext(Dispatchers.IO){WdClient.directRequests(c).getJSONArray("tickets")}
                        m.result=if(list.length()==0)"暂无申请" else (0 until list.length()).joinToString("\n"){i->
                            val row=list.getJSONObject(i)
                            val item=row.getJSONObject("intent")
                            val direction=if(item.getBoolean("upload"))"发往 Big" else "从 Big 接收"
                            val phase=if(row.getBoolean("approved"))"已授权" else "等待确认"
                            "$direction · "+item.getInt("entries")+" 项 · "+item.getLong("bytes")+" B · $phase"
                        }
                    }
                })
            }
            }
            items(WdConsolePolicy.devices){id->
                OutlinedCard(Modifier.fillMaxWidth(),shape=RoundedCornerShape(16.dp),border=BorderStroke(1.dp,MaterialTheme.colorScheme.outlineVariant),colors=CardDefaults.outlinedCardColors(containerColor=consoleCardSurface())){Column(Modifier.padding(14.dp),verticalArrangement=Arrangement.spacedBy(8.dp)){
                    Text(when(id){"flip"->"Flip 2";"tv"->"雷鸟电视";else->"中兴手机"},fontSize=16.sp,fontWeight=FontWeight.SemiBold)
                    ConsoleToolSection("连接与诊断"){
                        CompactConsoleButton("检查设备",!m.busy,{execute("连接检查"){
                            val r=request(c,"POST","/api/$id/reconnect");m.result=if(r.optBoolean("online"))"Big 确认设备已连接" else "未确认设备连接"
                        }})
                        var diagnostic by remember{mutableStateOf("version")}
                        var menu by remember{mutableStateOf(false)}
                        val choices=mapOf("version" to "安卓版本","display" to "屏幕分辨率","uptime" to "运行时长","storage" to "共享存储","power" to "电源状态")+
                            (if(id=="flip")mapOf("display-density" to "屏幕密度","build" to "系统构建号","battery" to "电池状态") else emptyMap())
                        Row(Modifier.horizontalScroll(rememberScrollState()),horizontalArrangement=Arrangement.spacedBy(8.dp)){
                            Box{CompactConsoleButton(choices[diagnostic].orEmpty(),!m.busy,{menu=true});DropdownMenu(menu,{menu=false}){for((k,v) in choices)DropdownMenuItem(text={Text(v)},onClick={diagnostic=k;menu=false})}}
                            CompactConsoleButton("运行诊断",!m.busy,{execute("只读诊断"){val r=request(c,"POST","/api/$id/diagnostics",mapOf("command" to diagnostic));val t=r.optString("output");check(t.length<=4000);m.detail=m.detail+("diagnostic:$id" to JSONObject().put("output",t))}})
                        }
                        m.detail["diagnostic:$id"]?.optString("output")?.let{Text(it,style=MaterialTheme.typography.bodySmall)}
                    }
                    if(id=="flip")ConsoleToolSection("屏幕 · Flip 2 虚拟屏"){
                        Text(m.virtualStatus,fontSize=12.sp,color=MaterialTheme.colorScheme.onSurfaceVariant)
                        var apps by remember{mutableStateOf(false)}
                        Row(Modifier.horizontalScroll(rememberScrollState()),horizontalArrangement=Arrangement.spacedBy(8.dp)){
                            Box{CompactConsoleButton(mapOf("Calculator" to "计算器","Clock" to "时钟","Compass" to "指南针")[m.virtualApp].orEmpty(),!m.virtualTracked&&!m.busy,{apps=true});DropdownMenu(apps,{apps=false}){for((key,label) in mapOf("Calculator" to "计算器","Clock" to "时钟","Compass" to "指南针"))DropdownMenuItem(text={Text(label)},onClick={apps=false;m.virtualApp=key})}}
                            if(!m.virtualTracked)CompactConsoleButton("开启虚拟屏",!m.busy,{mutation("开启 Flip2 虚拟屏，不占主屏"){val r=request(c,"POST","/api/flip/virtual/start",mapOf("app" to m.virtualApp));check(r.optString("state")=="starting");m.virtualTracked=true;m.virtualStatus="正在打开虚拟屏"}})
                            else CompactConsoleButton("关闭虚拟屏",!m.busy,{execute("关闭虚拟屏"){request(c,"POST","/api/flip/virtual/close");m.virtualTracked=false;m.virtualFrame=null;m.virtualStatus="虚拟屏已关闭"}})
                        }
                        if(!m.virtualTracked)CompactConsoleButton("检查虚拟屏",!m.busy,{execute("检查虚拟屏"){val r=request(c,"POST","/api/flip/virtual/check");m.virtualStatus=if(r.optBoolean("ready"))"虚拟屏已就绪" else "虚拟屏未就绪"}})
                        m.virtualFrame?.let{bitmap->Image(bitmap.asImageBitmap(),"虚拟屏画面",Modifier.fillMaxWidth().heightIn(max=400.dp))}
                        Text("主屏预览须保留现有单次授权及通知回执安全门槛，当前不开放自动转主屏。",style=MaterialTheme.typography.bodySmall)
                    }
                    ConsoleToolSection("文件"){
                        CompactConsoleButton("浏览共享目录",!m.busy,{execute("设备共享目录"){
                            val r=request(c,"GET","/api/device-files/$id/status");check(r.optBoolean("online"))
                            val roots=checkNotNull(r.optJSONObject("roots"));m.deviceRoots=listOf("Download","Documents","Pictures").filter{roots.has(it)};m.deviceId=id;m.deviceRoot="";m.deviceParts=emptyList();m.deviceFolder=null
                        }})
                    }
                }}
            }
        }else{
            val rows=m.status?.optJSONArray("services").objects()
            val serviceRows=rows.filter{it.optString("id") in WdConsolePolicy.mainIds}
            if(detail==null)item(span={GridItemSpan(maxLineSpan)}){
                Column(verticalArrangement=Arrangement.spacedBy(10.dp)){
                    Row(Modifier.fillMaxWidth(), horizontalArrangement=Arrangement.SpaceBetween,verticalAlignment=Alignment.CenterVertically){
                        Text("运行状态",fontWeight=FontWeight.SemiBold,fontSize=20.sp)
                        val at=m.status?.opt("at")
                        val time=when(at){is Number->java.text.SimpleDateFormat("HH:mm:ss",java.util.Locale.ROOT).format(java.util.Date(at.toLong()));is String->at.takeLast(8);else->""}
                        Text(if(time.isNotBlank())"更新于 $time" else "待刷新",style=MaterialTheme.typography.labelSmall,color=MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Row(horizontalArrangement=Arrangement.spacedBy(8.dp)){
                        for(label in listOf("运行中","异常","未运行")){
                            val num=serviceRows.count{WdConsolePolicy.statusName(it.optString("status"))==label}
                            Surface(Modifier.weight(1f),shape=RoundedCornerShape(14.dp),color=consoleCardSurface(),border=BorderStroke(1.dp,MaterialTheme.colorScheme.outlineVariant)){
                                Column(Modifier.padding(12.dp),verticalArrangement=Arrangement.spacedBy(4.dp)){
                                    Text(label,fontSize=12.sp,color=MaterialTheme.colorScheme.onSurfaceVariant)
                                    Text(if(m.status==null)"—" else num.toString(),fontSize=26.sp,fontWeight=FontWeight.SemiBold)
                                }
                            }
                        }
                    }
                    Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween,verticalAlignment=Alignment.CenterVertically){
                        Text("服务管理",fontSize=20.sp,fontWeight=FontWeight.SemiBold)
                        Text("${sorted.size} 项服务",style=MaterialTheme.typography.labelMedium,color=MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
            items(detail?.let{listOf(it)}?:sorted,key={it},span={if(detail!=null)GridItemSpan(maxLineSpan) else GridItemSpan(1)}){id->
                if(id=="chat"){
                    OutlinedCard(Modifier.fillMaxWidth()){
                        Column(Modifier.padding(14.dp)){
                            Row(verticalAlignment=Alignment.CenterVertically){ androidx.compose.foundation.Image(androidx.compose.ui.res.painterResource(com.watchingdotmobile.R.drawable.wd_launcher_foreground),null,Modifier.size(36.dp)); Spacer(Modifier.width(8.dp)); Text("消息",fontSize=18.sp,fontWeight=FontWeight.SemiBold) }
                            controls(id)
                            OutlinedButton(onClick={visitService("chat")},modifier=Modifier.fillMaxWidth()){Text("打开消息与历史通知")}
                        }
                    }
                    return@items
                }
                val row=rows.firstOrNull{it.optString("id")==id}
                val open=detail==id
                OutlinedCard(Modifier.fillMaxWidth(),shape=RoundedCornerShape(16.dp),border=BorderStroke(1.dp,MaterialTheme.colorScheme.outlineVariant),colors=CardDefaults.outlinedCardColors(containerColor=consoleCardSurface())){Column(Modifier.padding(14.dp),verticalArrangement=Arrangement.spacedBy(8.dp)){
                    Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween,verticalAlignment=Alignment.CenterVertically){
                        ServiceGlyph(id); Spacer(Modifier.width(8.dp)); Text(if(id=="receiver")"Flip2 推送" else row?.optString("name")?.takeIf{it.isNotBlank()}?:labels.getValue(id),modifier=Modifier.weight(1f),fontSize=18.sp,fontWeight=FontWeight.SemiBold)
                        val status=row?.let{WdConsolePolicy.statusName(it.optString("status"))}
                        val tone=when(status){"运行中"->if(MaterialTheme.colorScheme.surface.luminance()<.35f)Color(0xFF54D7BD) else Color(0xFF007C69);"异常"->MaterialTheme.colorScheme.error;else->MaterialTheme.colorScheme.onSurfaceVariant}
                        if(status!=null)Surface(shape=RoundedCornerShape(20.dp),border=BorderStroke(1.dp,tone.copy(alpha=.45f)),color=tone.copy(alpha=.08f)){Text(status,Modifier.padding(horizontal=10.dp,vertical=5.dp),fontSize=12.sp,color=tone)}
                    }

                    m.servicePending[id]?.let{Text(actionLabels[it].orEmpty()+"中…",style=MaterialTheme.typography.bodySmall)}
                    m.serviceFailures[id]?.let{Text(it,style=MaterialTheme.typography.bodySmall,color=MaterialTheme.colorScheme.error)}
                    Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.spacedBy(6.dp)){
                        WdConsolePolicy.actions.forEach{a->
                            val can=!m.busy&&!serviceBusy(id)&&m.status?.let{WdConsolePolicy.actionAllowed(it,id,a,System.currentTimeMillis())}==true
                            CompactConsoleButton(actionLabels.getValue(a),can,{serviceMutation(id,a)})
                        }
                    }

                    if(!open)controls(id)
                    OutlinedButton(onClick={
                        visitService(if(open)null else id)

                    },modifier=Modifier.fillMaxWidth().heightIn(min=48.dp)){
                        Text(if(open)"返回服务中心" else "查看详情")
                    }
                    if(open){
                        Column(verticalArrangement=Arrangement.spacedBy(6.dp)){
                    row?.optString("detail")?.takeIf{it.isNotBlank()}?.let{Text(it.take(400),style=MaterialTheme.typography.bodySmall)}
                    val children=when(id){"webdav"->rows.filter{it.optString("id") in listOf("webdav-c","webdav-d")};"obs-camera"->rows.filter{it.optString("id")=="relay"};"obs-desktop"->rows.filter{it.optString("id")=="obs-notifier"};else->emptyList()}
                    children.forEach{child->val childId=child.optString("id")
                        HorizontalDivider();Text(child.optString("name")+" · "+WdConsolePolicy.statusName(child.optString("status")),style=MaterialTheme.typography.titleSmall)
                        m.serviceFailures[childId]?.let{Text(it,style=MaterialTheme.typography.bodySmall,color=MaterialTheme.colorScheme.error)}
                        Row(horizontalArrangement=Arrangement.spacedBy(4.dp)){WdConsolePolicy.actions.forEach{a->CompactConsoleButton(actionLabels.getValue(a),!m.busy&&!serviceBusy(childId)&&m.status?.let{WdConsolePolicy.actionAllowed(it,childId,a,System.currentTimeMillis())}==true,{serviceMutation(childId,a)})}}
                    }

                        Text("资源占用",fontSize=14.sp,fontWeight=FontWeight.Medium)
                        val metrics=listOf("cpu" to "CPU","gpu" to "GPU","memMiB" to "内存","vramMiB" to "显存")
                        for(pair in metrics.chunked(2)){
                            Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.spacedBy(8.dp)){
                                for((key,label) in pair){
                                    val value=serviceMetric(m.current,id,key)
                                    Surface(Modifier.weight(1f),shape=RoundedCornerShape(10.dp),color=consoleCardSurface(),border=BorderStroke(1.dp,MaterialTheme.colorScheme.outlineVariant)){
                                        Column(Modifier.padding(10.dp)){
                                            Text(label,fontSize=12.sp,color=MaterialTheme.colorScheme.onSurfaceVariant)
                                            Text(value+if(value=="未采到")"" else if(key in listOf("cpu","gpu"))"%" else " MiB",fontSize=14.sp,fontWeight=FontWeight.Medium)
                                        }
                                    }
                                }
                            }
                        }
                        val detail=m.detail[id]
                        when(id){
                            "webdav"->{
                                val mounts=detail?.optJSONArray("mounts").objects()
                                if(detail==null)Text("尚未确认目录列表。")
                                OutlinedTextField(m.registerPath,{m.registerPath=it.take(2048)},label={Text("Big 上的批准目录")},singleLine=true)
                                TextButton(enabled=detail?.optBoolean("directoryPolicyReady")==true&&!m.busy&&m.registerPath.isNotBlank(),onClick={mutation("登记额外WebDAV目录"){val r=request(c,"POST","/api/webdav/mounts/register",mapOf("path" to m.registerPath.trim()));check(r.optString("id").matches(Regex("[0-9a-f]{24}"))&&!r.optBoolean("sharing"));m.registerPath="";readDetail(c,m,id);m.result="目录已登记，尚未实际共享"}}){Text("登记目录")}

                                for(mount in mounts){
                                    val key=mount.optString("id")
                                    Text(mount.optString("path").take(2048),style=MaterialTheme.typography.bodyMedium)
                                    Text(if(mount.optBoolean("sharing"))"共享中" else "未共享")
                                    Row(horizontalArrangement=Arrangement.spacedBy(4.dp)){
                                        for(a in listOf("start","pause","restart")){
                                            val ready=detail?.optBoolean("controlsReady")==true
                                            val can=ready&&!m.busy&&key.matches(Regex("[0-9a-f]{24}"))&&if(a=="start")!mount.optBoolean("sharing") else mount.optBoolean("sharing")
                                            OutlinedButton(enabled=can,onClick={mutation("目录 ${a}"){val r=request(c,"POST","/api/webdav/mounts/$a",mapOf("id" to key));check(r.optString("id")==key&&r.optBoolean("workerReady")== (a!="pause"));m.result="目录操作已确认";readDetail(c,m,id)}},contentPadding=PaddingValues(5.dp)){Text(when(a){"start"->"启动";"pause"->"暂停";else->"重启"})}
                                        }
                                    }
                                    Row{
                                        TextButton(enabled=mount.optBoolean("sharing")&&!m.busy&&key.matches(Regex("[0-9a-f]{24}")),onClick={execute("浏览目录"){val r=request(c,"GET","/api/webdav/mounts/$key/contents");check(r.optString("id")==key);m.browsingId=key;m.browsing=r;m.browsingParts=emptyList()}}){Text("浏览共享目录")}
                                        TextButton(enabled=!m.busy&&key.matches(Regex("[0-9a-f]{24}")),onClick={mutation("取消登记该目录"){val r=request(c,"POST","/api/webdav/mounts/unregister",mapOf("id" to key));check(r.optString("id")==key&&r.optBoolean("removed"));readDetail(c,m,id);m.result="已取消登记"}}){Text("取消登记")}
                                    }
                                }
                            }
                            "receiver"->{
                                Text("Windows 系统弹窗：${if(detail?.has("enabled")==true)if(detail.optBoolean("enabled"))"已开启" else "已关闭" else "未确认"}")
                                Switch(checked=detail?.optBoolean("enabled")==true,enabled=detail?.has("enabled")==true&&!m.busy,onCheckedChange={value->mutation("修改 Windows 系统弹窗"){val r=request(c,"PUT","/api/wd/v1/admin/windows-banners",mapOf("enabled" to value.toString()));check(r.opt("enabled")==value);m.detail=m.detail+(id to r);m.result="Big 已确认弹窗设置"}})
                                TextButton(onClick=chat){Text("互通消息 / 历史通知")}
                                NativeNoticeComposer(c,state,m.busy){label,block->execute(label,block)}
                            }
                            "obs-camera"->{
                                Text("在线：${detail?.optBoolean("online")==true} · 采集：${detail?.optString("capture")?:"未确认"}")
                                TextButton(enabled=!m.busy,onClick={execute("录像目录"){readDetail(c,m,"archive")}}){Text("查看手机录像目录")}
                                val archive=m.detail["archive"]
                                if(archive!=null) ArchivePicker(archive){clip,title,bytes->media=WdMediaSelection(WdMediaPolicy.ARCHIVE+clip,title,bytes)}
                                OutlinedButton(enabled=detail?.optBoolean("live")==true,onClick={media=WdMediaSelection(WdMediaPolicy.CAMERA+"index.m3u8","手机监控直播")}){Text("观看直播")}
                            }
                            "obs-desktop"->{
                                Text("桌面直播：${if(detail?.has("enabled")==true)if(detail.optBoolean("enabled"))"已开启" else "已关闭" else "未确认"}")
                                OutlinedButton(enabled=detail?.optBoolean("active")==true,onClick={media=WdMediaSelection(WdMediaPolicy.DESKTOP+"index.m3u8","桌面直播")}){Text("观看直播")}
                                Row(horizontalArrangement=Arrangement.spacedBy(6.dp)){
                                    for(a in listOf("on","off"))OutlinedButton(enabled=!m.busy&&detail?.let{WdConsolePolicy.mediaAllowed(a,it,false)}==true,onClick={mutation(if(a=="on")"开启桌面直播" else "关闭桌面直播"){val q=request(c,"GET","/api/services/obs-desktop/live/status");check(WdConsolePolicy.mediaAllowed(a,q,false));val r=request(c,"POST","/api/services/obs-desktop/live/control",mapOf("mode" to a));check(r.opt("enabled")== (a=="on"));readDetail(c,m,id);m.result="推流设置已确认；实际画面需验证"}}){Text(if(a=="on")"开启直播" else "关闭直播")}
                                }
                                Row(horizontalArrangement=Arrangement.spacedBy(6.dp)){
                                    for(a in listOf("recordings","replay"))TextButton(enabled=!m.busy,onClick={mutation(if(a=="recordings")"在Big打开录像目录" else "在Big打开回放目录"){val r=request(c,"POST","/api/services/obs-desktop/directory",mapOf("folder" to a));check(r.optBoolean("ok"));m.result="Big 已确认打开目录"}}){Text(if(a=="recordings")"录像目录" else "回放目录")}
                                }
                            }
                            "codex-proxy"->{
                                NativeProxyIngress(c,detail,row?.optString("status"))
                                detail?.let{snapshot->
                                    NativeProxySettings(snapshot,m.busy){field,next->
                                        mutation("保存代理设置 · "+next.optString(field)){
                                            request(c,"POST","/api/codex-proxy/admin/config",mapOf("config" to next.toString()))
                                            readDetail(c,m,id)
                                            val actual=m.detail[id]?.optJSONObject("config")
                                            check(actual!=null&&actual.optString(field)==next.optString(field))
                                            m.result="代理设置已核对"
                                        }
                                    }
                                    NativeProxyAudit(snapshot)
                                }
                                for(k in detail?.optJSONArray("keys").objects()){
                                    val u=k.optJSONObject("usage")
                                    val key=k.optString("id");val name=k.optString("label").take(80);val enabled=k.isNull("revokedAt")
                                    Text("$name · ${if(enabled)"启用" else "停用"} · 调用 ${number(u,"requests")} · 输入 ${number(u,"inputTokens")} · 输出 ${number(u,"outputTokens")}")
                                    if(WdConsolePolicy.keyId(key)){NativeProxySecret(c,key)
                                        OutlinedTextField(m.keyRename[key]?:name,{m.keyRename=m.keyRename+(key to it.take(64))},singleLine=true,label={Text("Key 名称")})
                                        Row(horizontalArrangement=Arrangement.spacedBy(4.dp)){
                                            TextButton(enabled=!m.busy&&!m.keyRename[key].isNullOrBlank(),onClick={mutation("修改 Key 名称"){val label=checkNotNull(m.keyRename[key]).trim();request(c,"POST","/api/codex-proxy/admin/update-key",mapOf("id" to key,"label" to label));readDetail(c,m,id);check(m.detail[id]?.optJSONArray("keys").objects().any{it.optString("id")==key&&it.optString("label")==label});m.result="名称已核对"}}){Text("保存名称")}
                                            TextButton(enabled=!m.busy,onClick={mutation(if(enabled)"停用 Key" else "重新启用 Key"){request(c,"POST","/api/codex-proxy/admin/update-key",mapOf("id" to key,"enabled" to (!enabled).toString()));readDetail(c,m,id);check(m.detail[id]?.optJSONArray("keys").objects().any{it.optString("id")==key&&it.isNull("revokedAt")==!enabled});m.result="状态已核对"}}){Text(if(enabled)"停用" else "启用")}
                                            if(!enabled)TextButton(enabled=!m.busy,onClick={mutation("永久删除已停用 Key"){request(c,"POST","/api/codex-proxy/admin/delete-key",mapOf("id" to key));readDetail(c,m,id);check(m.detail[id]!=null&&m.detail[id]?.optJSONArray("keys").objects().none{it.optString("id")==key});m.result="已确认删除"}}){Text("删除")}
                                        }
                                        FilterChip(selected=key in m.selectedKeys,onClick={m.selectedKeys=if(key in m.selectedKeys)m.selectedKeys-key else m.selectedKeys+key},label={Text("统计 $name")})
                                    }
                                }
                                val models=detail?.optJSONArray("supportedModels").strings().take(256)
                                var modelMenu by remember{mutableStateOf(false)}
                                Box{OutlinedButton(onClick={modelMenu=true}){Text("模型筛选 (${m.selectedModels.size})")};DropdownMenu(modelMenu,{modelMenu=false}){for(model in models)DropdownMenuItem(text={Text((if(model in m.selectedModels)"✓ " else "")+model)},onClick={m.selectedModels=if(model in m.selectedModels)m.selectedModels-model else m.selectedModels+model})}}
                                Row(horizontalArrangement=Arrangement.spacedBy(5.dp)){for(t in listOf(5,24,168))FilterChip(selected=m.quotaPeriod==t,onClick={m.quotaPeriod=t},label={Text(if(t==168)"7天" else "${t}小时")})}
                                Text("同一上游额度由所有 Key 共享。点击刷新查询当前额度。",style=MaterialTheme.typography.bodySmall)
                                Row(horizontalArrangement=Arrangement.spacedBy(6.dp)){
                                for(force in listOf(false,true))OutlinedButton(enabled=!m.busy,onClick={execute("查询实际额度统计"){
                                    val end=System.currentTimeMillis()
                                    val q=JSONObject().put("from",end-m.quotaPeriod*3600000L).put("to",end).put("keys",JSONArray(m.selectedKeys.toList())).put("models",JSONArray(m.selectedModels.toList())).put("interval","auto")
                                    if(force)q.put("refreshQuota",true)
                                    for(attempt in 0..8){
                                        val report=request(c,"POST","/api/codex-proxy/admin/statistics",mapOf("config" to q.toString()))
                                        m.detail=m.detail+("proxyStatistics" to report)
                                        if(!report.optBoolean("quotaRefreshPending"))break
                                        q.remove("refreshQuota")
                                        if(attempt<8)delay(1200)
                                    }
                                }}){Text(if(force)"刷新额度" else "查询统计")}
                                }
                                m.detail["proxyStatistics"]?.let{report->
                                    if(report.optBoolean("quotaRefreshPending"))Text(if(m.busy)"额度刷新中，暂显示上次结果。" else "刷新尚未确认，请稍后查询统计。")
                                    for(account in report.optJSONArray("accounts").objects()){
                                        val snapshot=account.optJSONObject("snapshot")
                                        for((window,title) in listOf("five" to "5小时","week" to "周额度")){
                                            val w=snapshot?.optJSONObject(window);val reset=w?.optLong("reset",0)?:0
                                            Text("$title：${w?.let{number(it,"remaining")+"%"}?:"未确认"} · ${if(reset>0)java.text.SimpleDateFormat("yyyy-MM-dd HH:mm",java.util.Locale.ROOT).format(java.util.Date(reset*1000))+" 刷新" else "刷新时间未知"}")
                                        }
                                    }
                                    var metricMenu by remember{mutableStateOf(false)}
                                    val metricNames=mapOf("totalTokens" to "全部Token","inputTokens" to "输入Token","cachedInputTokens" to "缓存输入","outputTokens" to "输出Token","reasoningOutputTokens" to "推理输出")
                                    Box{OutlinedButton(onClick={metricMenu=true}){Text(metricNames[m.quotaMetric].orEmpty())};DropdownMenu(metricMenu,{metricMenu=false}){for((k,v) in metricNames)DropdownMenuItem(text={Text(v)},onClick={m.quotaMetric=k;metricMenu=false})}}
                                    val timeline=report.optJSONArray("timeline").objects()
                                    val points=timeline.groupBy{it.optLong("at")}.toSortedMap().map{(at,rows)->
                                        val values=JSONObject()
                                        for(kind in listOf("official","estimated")){val r=rows.filter{it.optString("kind")==kind&&it.has(m.quotaMetric)&&!it.isNull(m.quotaMetric)};if(r.isNotEmpty())values.put("$kind:main",r.sumOf{it.optLong(m.quotaMetric)})}
                                        JSONObject().put("t",at).put("v",values)
                                    }
                                    ResourceGraph(JSONObject().put("labels",JSONObject().put("official:main","官方实报").put("estimated:main","估算")).put("points",JSONArray(points)))
                                }
                                Text("手机私网入口仅可复制公开 ID。",style=MaterialTheme.typography.bodySmall)
                            }
                        }
                        }
                    }
                }}
            }
            if(detail==null)item(span={GridItemSpan(maxLineSpan)}){OutlinedCard(Modifier.fillMaxWidth(),shape=RoundedCornerShape(16.dp),border=BorderStroke(1.dp,MaterialTheme.colorScheme.outlineVariant),colors=CardDefaults.outlinedCardColors(containerColor=consoleCardSurface())){Column(Modifier.padding(14.dp),verticalArrangement=Arrangement.spacedBy(8.dp)){
                Text("资源图表",fontSize=20.sp,fontWeight=FontWeight.SemiBold)
                var menu by remember{mutableStateOf(false)}
                var periodMenu by remember{mutableStateOf(false)}
                val names=mapOf("cpu" to "CPU","memMiB" to "内存","gpu" to "GPU","vramMiB" to "显存")
                Row(horizontalArrangement=Arrangement.spacedBy(10.dp),verticalAlignment=Alignment.CenterVertically){
                    Text("指标",fontSize=13.sp)
                    Box{CompactConsoleButton(names[m.metric].orEmpty()+" ▾",true,{menu=true});DropdownMenu(menu,{menu=false}){for(metric in WdConsolePolicy.metrics)DropdownMenuItem(text={Text(names[metric].orEmpty())},onClick={menu=false;m.metric=metric})}}
                    Text("时段",fontSize=13.sp)
                    Box{CompactConsoleButton("${m.minutes} 分钟 ▾",true,{periodMenu=true});DropdownMenu(periodMenu,{periodMenu=false}){for(t in listOf(15,60))DropdownMenuItem(text={Text("$t 分钟")},onClick={m.minutes=t;periodMenu=false})}}
                }
                if(m.metric=="cpu"){
                    Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically,horizontalArrangement=Arrangement.spacedBy(8.dp)){
                        Text("CPU 合并阈值",fontSize=13.sp)
                        Slider(value=m.threshold,onValueChange={m.threshold=it},valueRange=0f..100f,modifier=Modifier.weight(1f))
                        Text("%.1f%%".format(java.util.Locale.ROOT,m.threshold),fontSize=12.sp)
                    }
                }
                ResourceGraph(m.history,resourceMode=true,threshold=if(m.metric=="cpu")m.threshold else null,unit=if(m.metric in listOf("cpu","gpu"))"%" else " MiB")
                Text(m.history?.optJSONArray("points")?.length()?.let{"$it 个采样点"}?:"加载中…",style=MaterialTheme.typography.bodySmall)
            }}}
            if(detail==null)item(span={GridItemSpan(maxLineSpan)}){TextButton(onClick={m.showNotes=!m.showNotes}){Text("${m.release?.optString("version")?:"版本未确认"} · 更新日志")}
                if(m.showNotes){
                    Text(m.release?.optString("publishedAt")?:"发布时间未确认")
                    val fallback=remember{runCatching{JSONArray(c.assets.open("wd-console-release-notes.json").bufferedReader().use{it.readText()})}.getOrNull()}
                    val notes=m.release?.optJSONArray("notes")?.takeIf{it.length()<=100}?:fallback
                    for(n in notes.objects().take(12)){Text(n.optString("title"),style=MaterialTheme.typography.titleSmall);Text(n.optString("date"),style=MaterialTheme.typography.bodySmall);for(i in n.optJSONArray("items").strings())Text("• $i",style=MaterialTheme.typography.bodySmall)}
                }
            }
        }
    }
}
    }
    if(tools) serviceContent() else ModalNavigationDrawer(
        drawerState=drawer,
        gesturesEnabled=drawer.isOpen,
        drawerContent={
            ModalDrawerSheet {
                Column(Modifier.verticalScroll(rememberScrollState()).padding(12.dp)) {
                    @Composable fun destination(id:String?, title:String) {
                        NavigationDrawerItem(
                            selected=detail==id,
                            label={Text(title)},
                            badge={if(id!=null && id in pins)Text("置顶")},
                            colors=NavigationDrawerItemDefaults.colors(
                                selectedContainerColor=Color(0xFF0078D4),
                                selectedTextColor=Color.White,
                                selectedBadgeColor=Color.White
                            ),
                            onClick={chooseService(id)}
                        )
                    }
                    destination(null,"服务中心")
                    val services=m.status?.optJSONArray("services").objects()
                    sorted.forEach { id ->
                        val title=when(id){
                            "chat" -> "消息"
                            "receiver" -> "Flip2 推送"
                            else -> services.firstOrNull{it.optString("id")==id}?.optString("name")?.takeIf{it.isNotBlank()} ?: labels[id] ?: id
                        }
                        destination(id,title)
                    }
                }
            }
        }
    ){serviceContent()}
}
@Composable private fun ConsoleToolSection(title:String,content:@Composable ColumnScope.()->Unit){
    Surface(Modifier.fillMaxWidth(),shape=RoundedCornerShape(12.dp),color=consoleCardSurface(),border=BorderStroke(1.dp,MaterialTheme.colorScheme.outlineVariant)){
        Column(Modifier.padding(12.dp),verticalArrangement=Arrangement.spacedBy(6.dp)){
            Text(title,fontSize=14.sp,fontWeight=FontWeight.SemiBold)
            content()
        }
    }
}
@Composable private fun consoleCardSurface():Color=if(MaterialTheme.colorScheme.surface.luminance()<.35f)Color(0xFF121212) else Color(0xFFFFFFFF)
@Composable private fun ServiceGlyph(id:String){
    val ink=MaterialTheme.colorScheme.onSurface
    Canvas(Modifier.size(20.dp)){
        val w=size.width; val h=size.height; val stroke=1.65.dp.toPx()
        fun line(x:Float,y:Float,x2:Float,y2:Float)=drawLine(ink,Offset(w*x,h*y),Offset(w*x2,h*y2),stroke)
        when(id){
            "receiver"->{drawRoundRect(ink,Offset(w*.25f,h*.08f),androidx.compose.ui.geometry.Size(w*.5f,h*.84f),androidx.compose.ui.geometry.CornerRadius(w*.1f),style=Stroke(stroke));drawCircle(ink,stroke*.5f,Offset(w*.5f,h*.77f))}
            "obs-camera"->{drawRoundRect(ink,Offset(w*.08f,h*.22f),androidx.compose.ui.geometry.Size(w*.58f,h*.56f),androidx.compose.ui.geometry.CornerRadius(w*.06f),style=Stroke(stroke));line(.66f,.40f,.93f,.23f);line(.93f,.23f,.93f,.77f);line(.93f,.77f,.66f,.60f)}
            "obs-desktop"->{drawRoundRect(ink,Offset(w*.08f,h*.12f),androidx.compose.ui.geometry.Size(w*.84f,h*.60f),androidx.compose.ui.geometry.CornerRadius(w*.05f),style=Stroke(stroke));line(.5f,.73f,.5f,.87f);line(.29f,.87f,.71f,.87f)}
            "codex-proxy"->{drawRect(ink,Offset(w*.08f,h*.08f),androidx.compose.ui.geometry.Size(w*.32f,h*.27f),style=Stroke(stroke));drawRect(ink,Offset(w*.6f,h*.65f),androidx.compose.ui.geometry.Size(w*.32f,h*.27f),style=Stroke(stroke));line(.24f,.35f,.24f,.78f);line(.24f,.78f,.6f,.78f);line(.76f,.65f,.76f,.22f);line(.76f,.22f,.4f,.22f)}
            else->{drawRoundRect(ink,Offset(w*.08f,h*.29f),androidx.compose.ui.geometry.Size(w*.84f,h*.47f),androidx.compose.ui.geometry.CornerRadius(w*.07f),style=Stroke(stroke));line(.1f,.55f,.9f,.55f);drawCircle(ink,stroke*.6f,Offset(w*.73f,h*.65f))}
        }
    }
}
@Composable internal fun CompactConsoleButton(label:String,enabled:Boolean,onClick:()->Unit,refresh:Boolean=false){
    val colors=MaterialTheme.colorScheme
    OutlinedButton(onClick=onClick,enabled=enabled,modifier=Modifier.heightIn(min=44.dp).widthIn(min=if(refresh)84.dp else 62.dp),shape=RoundedCornerShape(10.dp),border=BorderStroke(1.dp,colors.outlineVariant),colors=ButtonDefaults.outlinedButtonColors(containerColor=colors.surface,contentColor=colors.onSurface,disabledContentColor=colors.onSurface.copy(alpha=.35f)),contentPadding=PaddingValues(horizontal=10.dp,vertical=6.dp)){
        if(refresh){Icon(Icons.Default.Refresh,null,Modifier.size(17.dp));Spacer(Modifier.width(6.dp))}
        Text(label,fontSize=14.sp,maxLines=1)
    }
}
@Composable private fun ResourceGraph(data:JSONObject?,resourceMode:Boolean=false,threshold:Float?=null,unit:String=""){
    val points=data?.optJSONArray("points").objects().filter{it.optLong("t")>0}.sortedBy{it.optLong("t")}
    val labels=data?.optJSONObject("labels")
    if(points.size<2||labels==null){Text("暂无资源历史采样");return}
    val all=labels.keys().asSequence().filter{k->points.any{it.optJSONObject("v")?.has(k)==true}}.sortedWith(compareBy<String>{it!="system:main"}.thenBy{it}).toList()
    val other=if(threshold!=null)all.filter{k->k!="system:main"&&points.maxOf{it.optJSONObject("v")?.optDouble(k,0.0)?:0.0}<threshold} else emptyList()
    val keys=all.filterNot{it in other}+(if(other.isNotEmpty())listOf("__other__") else emptyList())
    fun sample(p:JSONObject,k:String):Double{
        val v=p.optJSONObject("v")?:return Double.NaN
        if(k!="__other__")return v.optDouble(k,Double.NaN)
        val values=other.map{v.optDouble(it,Double.NaN)}.filter{it.isFinite()}
        return if(values.isEmpty())Double.NaN else values.sum()
    }
    val ink=MaterialTheme.colorScheme.onSurface
    val grid=MaterialTheme.colorScheme.outlineVariant
    val dark=MaterialTheme.colorScheme.surface.luminance()<.35f
    val colors=if(dark)listOf(Color(0xFFF5F5F5),Color(0xFF54D7BD),Color(0xFFFFBC73),Color(0xFFC2A9FF),Color(0xFFFF95A2),Color(0xFFCEE78D)) else listOf(Color(0xFF333333),Color(0xFF007C69),Color(0xFFA45100),Color(0xFF7650C1),Color(0xFFB52853),Color(0xFF5C781C))
    val max=keys.flatMap{k->points.map{sample(it,k)}}.filter{it.isFinite()&&it>=0}.maxOrNull()?.coerceAtLeast(1.0)?:1.0
    Column(Modifier.fillMaxWidth(),verticalArrangement=Arrangement.spacedBy(8.dp)){
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),horizontalArrangement=Arrangement.spacedBy(12.dp)){
        for((j,k) in keys.withIndex())Text("━ "+when(k){"system:main"->"系统总用量";"__other__"->"其他";else->labels.optString(k)},color=colors[j%colors.size],style=MaterialTheme.typography.labelSmall)
    }
    Canvas(Modifier.fillMaxWidth().height(if(resourceMode)256.dp else 180.dp)){
        val l=46.dp.toPx();val r=size.width-12.dp.toPx();val top=12.dp.toPx();val b=size.height-28.dp.toPx()
        val paint=android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply{color=ink.toArgb();textSize=11.sp.toPx()}
        for(i in 0..4){
            val y=b-(b-top)*i/4
            drawLine(grid,Offset(l,y),Offset(r,y),1.dp.toPx())
            drawIntoCanvas{it.nativeCanvas.drawText("%.1f".format(java.util.Locale.ROOT,max*i/4)+unit,0f,y-3.dp.toPx(),paint)}
        }
        val fmt=java.text.SimpleDateFormat("HH:mm",java.util.Locale.ROOT)
        for(i in 0..3){
            val t=points.first().optLong("t")+(points.last().optLong("t")-points.first().optLong("t"))*i/3
            val x=l+(r-l)*i/3
            drawIntoCanvas{it.nativeCanvas.drawText(fmt.format(java.util.Date(t)),(x-15.dp.toPx()).coerceAtMost(size.width-35.dp.toPx()),size.height-7.dp.toPx(),paint)}
        }
        for((j,k) in keys.withIndex()){
            var prev:Offset?=null
            for((i,p) in points.withIndex()){
                if(resourceMode && i>0 && p.optLong("t")-points[i-1].optLong("t")>25000L)prev=null
                val x=sample(p,k)
                if(!x.isFinite()||x<0){prev=null;continue}
                val first=points.first().optLong("t");val last=points.last().optLong("t");val span=(last-first).coerceAtLeast(1L)
                val next=Offset(l+((p.optLong("t")-first).toDouble()/span*(r-l)).toFloat(),b-(x/max*(b-top)).toFloat())
                prev?.let{drawLine(colors[j%colors.size],it,next,2.dp.toPx())};prev=next
            }
        }
    }
    if(other.isNotEmpty())Text("其他包含 "+other.size+" 项",style=MaterialTheme.typography.labelSmall)
    }
}







@Composable
private fun ArchivePicker(archive:JSONObject, play:(String,String,Long)->Unit){
    val raw=archive.optJSONArray("entries")
    val total=archive.optInt("count",-1)
    val entries=remember(archive){raw.objects().mapNotNull{r->
        val start=r.optString("start");val bytes=r.optLong("bytes",-1)
        if(ArchiveTimeline.parseStart(start)==null||bytes<=0)null
        else ArchiveEntry(start,bytes,r.optString("playbackId").takeIf{it.matches(Regex("[a-f0-9]{64}"))})
    }}
    if(raw==null||total<0||raw.length()>240||raw.length()>total||entries.size!=raw.length()){Text("录像目录格式无法确认");return}
    Text("手机上共 $total 段 · 已列出 ${entries.size} 段")
    val dates=remember(entries){ArchiveTimeline.dates(entries)}
    if(dates.isEmpty()){Text(if(total>0)"目录未返回片段，无法确认录像" else "暂无已封存录像");return}
    var date by remember(dates){mutableStateOf(dates.first())}
    var draft by remember(date){mutableStateOf(date)}
    var from by remember(date){mutableIntStateOf(0)}
    var untilSlot by remember(date){mutableIntStateOf(48)}
    val day=remember(entries,date,total){ArchiveTimeline.day(total,entries,date)}
    val selected=remember(day,from,untilSlot){ArchiveTimeline.range(day.rows,from,untilSlot)}
    val valid=ArchiveTimeline.validDate(draft)&&draft>=dates.last()&&draft<=dates.first()
    @Composable fun choose(title:String,options:List<String>,select:(Int)->Unit){
        var expanded by remember{mutableStateOf(false)}
        Box{OutlinedButton(onClick={expanded=true}){Text(title)};DropdownMenu(expanded=expanded,onDismissRequest={expanded=false},modifier=Modifier.heightIn(max=320.dp)){
            options.forEachIndexed{i,item->DropdownMenuItem(text={Text(item)},onClick={expanded=false;select(i)})}
        }}
    }
    Row(verticalAlignment=Alignment.CenterVertically,horizontalArrangement=Arrangement.spacedBy(8.dp)){
        OutlinedTextField(value=draft,onValueChange={draft=it.take(10)},singleLine=true,label={Text("录像日期")},modifier=Modifier.weight(1f),isError=!valid)
        TextButton(enabled=valid,onClick={date=draft}){Text("应用")}
    }
    Row(Modifier.horizontalScroll(rememberScrollState()),horizontalArrangement=Arrangement.spacedBy(8.dp)){
        choose("已列日期",dates){date=dates[it]}
        OutlinedButton(onClick={from=0;untilSlot=48}){Text("全天 · ${day.rows.size} 段")}
    }
    Row(Modifier.horizontalScroll(rememberScrollState()),horizontalArrangement=Arrangement.spacedBy(8.dp)){
        choose("开始 "+ArchiveTimeline.label(from),(0..47).map{ArchiveTimeline.label(it)}){from=it;untilSlot=maxOf(untilSlot,it+1)}
        choose("结束 "+ArchiveTimeline.label(untilSlot),(from+1..48).map{ArchiveTimeline.label(it)}){untilSlot=from+1+it}
    }
    Text("$date · ${ArchiveTimeline.label(from)}–${ArchiveTimeline.label(untilSlot)} · ${selected.size} 段",fontWeight=FontWeight.Medium)
    if(total>entries.size)Text("目录只返回最新片段，更早未覆盖时间不能确认无录像",style=MaterialTheme.typography.bodySmall)
    BoxWithConstraints(Modifier.fillMaxWidth()){
        val cols=if(maxWidth<280.dp)3 else if(maxWidth<500.dp)4 else 6
        Column(verticalArrangement=Arrangement.spacedBy(4.dp)){
            day.slots.chunked(cols).forEach{line->Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.spacedBy(4.dp)){
                line.forEach{s->
                    val isSelected=s.index in from until untilSlot&&s.entries.isNotEmpty()
                    val fill=if(isSelected)Color(0xff0078d4) else if(s.playable>0)MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.surface
                    val ink=if(isSelected)Color.White else if(s.playable>0)MaterialTheme.colorScheme.surface else MaterialTheme.colorScheme.onSurface
                    OutlinedButton(enabled=s.entries.isNotEmpty(),onClick={from=s.index;untilSlot=s.index+1;if(s.entries.size==1)s.entries.first().let{e->e.playbackId?.let{play(it,e.start,e.bytes)}}},modifier=Modifier.weight(1f).heightIn(min=48.dp),contentPadding=PaddingValues(horizontal=2.dp,vertical=4.dp),colors=ButtonDefaults.outlinedButtonColors(containerColor=fill,contentColor=ink,disabledContainerColor=MaterialTheme.colorScheme.surface,disabledContentColor=MaterialTheme.colorScheme.onSurfaceVariant),border=BorderStroke(1.dp,MaterialTheme.colorScheme.outlineVariant)){
                        Column(horizontalAlignment=Alignment.CenterHorizontally){Text(ArchiveTimeline.label(s.index),fontSize=10.sp);Text(if(s.entries.isNotEmpty())"${s.entries.size}段" else if(s.unknown)"未知" else "—",fontSize=10.sp)}
                    }
                }
                repeat(cols-line.size){Spacer(Modifier.weight(1f))}
            }}
        }
    }
    if(selected.isEmpty())Text(if(day.slots.subList(from,untilSlot).any{it.unknown})"该时段目录未覆盖，无法确认录像" else "该时段未列出已封存录像")
    selected.forEach{entry->Row(verticalAlignment=Alignment.CenterVertically,horizontalArrangement=Arrangement.spacedBy(6.dp)){
        Text(entry.start.takeLast(8)+" · ${entry.bytes/1000000} MB",Modifier.weight(1f));TextButton(enabled=entry.playbackId!=null,colors=ButtonDefaults.textButtonColors(disabledContentColor=MaterialTheme.colorScheme.onSurfaceVariant),onClick={entry.playbackId?.let{play(it,entry.start,entry.bytes)}}){Text(if(entry.playbackId!=null)"回放" else "暂不可播")}
    }}
}
