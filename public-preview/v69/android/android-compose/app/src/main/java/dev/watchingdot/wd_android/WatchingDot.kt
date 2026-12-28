package dev.watchingdot.wd_android

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import dev.chrisbanes.haze.*
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.*
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.*
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

internal class Actions(
    val edit: (String) -> Unit, val send: () -> Unit, val pick: (Message?) -> Unit,
    val pull: () -> Unit, val pair: () -> Unit, val power: (Boolean) -> Unit,
    val permission: (Boolean) -> Unit, val dismiss: () -> Unit, val clearSuccess: () -> Unit,
    val older: () -> Unit = {}
)

private val light = lightColorScheme(
    primary = Color(0xFF262626), onPrimary = Color.White, background = Color.White, surface = Color.White,
    surfaceTint = Color.Transparent, onBackground = Color(0xFF181818),
    secondary = Color.DarkGray, tertiary = Color.DarkGray, outline = Color.Gray,
    surfaceContainerLowest = Color.White, surfaceContainerLow = Color(0xFFF8F8F8), surfaceContainer = Color(0xFFF2F2F2),
    surfaceContainerHigh = Color(0xFFEEEEEE), surfaceContainerHighest = Color(0xFFE6E6E6),
    surfaceBright = Color.White, surfaceDim = Color(0xFFDDDDDD),
    onSurface = Color(0xFF181818), surfaceVariant = Color(0xFFF2F2F2), onSurfaceVariant = Color(0xFF555555),
    secondaryContainer = Color(0xFFEAEAEA), onSecondaryContainer = Color(0xFF222222),
    primaryContainer = Color(0xFFEAEAEA), onPrimaryContainer = Color(0xFF222222), outlineVariant = Color(0xFFDADADA)
)
internal val night = darkColorScheme(
    primary=Color(0xFFF3F3F3), onPrimary=Color.Black,
    secondary=Color(0xFFD6D6D6), onSecondary=Color.Black,
    tertiary=Color(0xFFD6D6D6), onTertiary=Color.Black,
    background=Color.Black, onBackground=Color(0xFFF3F3F3),
    surface=Color.Black, surfaceVariant=Color(0xFF111111), surfaceTint=Color.Transparent,
    surfaceDim=Color.Black, surfaceBright=Color(0xFF252525),
    surfaceContainerLowest=Color.Black,surfaceContainerLow=Color(0xFF111111),surfaceContainer=Color(0xFF1A1A1A),
    surfaceContainerHigh=Color(0xFF252525),surfaceContainerHighest=Color(0xFF252525),
    onSurface=Color(0xFFF3F3F3),onSurfaceVariant=Color(0xFFBDBDBD),
    secondaryContainer=Color(0xFF252525),onSecondaryContainer=Color(0xFFF3F3F3),
    primaryContainer=Color(0xFF252525),onPrimaryContainer=Color(0xFFF3F3F3),
    tertiaryContainer=Color(0xFF252525),onTertiaryContainer=Color(0xFFF3F3F3),
    outline=Color(0xFF777777),outlineVariant=Color(0xFF3C3C3C)
)

@Composable
internal fun WatchingDot(
    state: Snapshot, online: Boolean?, busy: Boolean, draft: String, error: String?, success: String?,
    actions: Actions, dark: Boolean = isSystemInDarkTheme(), initialSettings: Boolean = false,
    themeMode:String?=null, changeTheme:((String)->Unit)?=null
) {
    val colors = if (dark) night else light
    MaterialTheme(colorScheme = colors) {
        val focus = LocalFocusManager.current
        var page by rememberSaveable { mutableStateOf(if(initialSettings) "settings" else "services") }
        val settings = page == "settings"
        val chatting = page == "chat"
        val haze = remember { HazeState() }
        val chatScroll = rememberLazyListState()
        var oldestRequest by remember { mutableIntStateOf(0) }
        val settingsScroll = rememberScrollState()
        var dockPx by remember { mutableIntStateOf(0) }
        val density = LocalDensity.current
        val measured = with(density) { dockPx.toDp() }
        val keyboard = WindowInsets.ime.getBottom(density) > 0
        fun select(next: String) {
            focus.clearFocus()
            page = next
        }
        BackHandler(page != "services") { select("services") }
        LaunchedEffect(success) {
            if (success != null) { delay(3200); actions.clearSuccess() }
        }
        Surface(color = colors.background, modifier = Modifier.fillMaxSize()) {
            Box(Modifier.fillMaxSize()) {
                BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding().imePadding(), contentAlignment = Alignment.TopCenter) {
                    val short = maxHeight < 400.dp
                    val compactTabs = maxWidth < 168.dp + 120.dp * density.fontScale
                    val iconOnly = maxWidth < 64.dp + 120.dp * density.fontScale
                    val minimum = (if (chatting) 58.dp else 0.dp) +
                        (if (keyboard) 0.dp else 64.dp) +
                        (if (error != null || success != null) 56.dp else 0.dp) + 12.dp
                    val inset = maxOf(minimum, measured) + 12.dp
                    Box(Modifier.widthIn(max = 760.dp).fillMaxSize()) {
                        Column(Modifier.fillMaxSize().hazeSource(haze)) {
                            var refreshSignal by remember { mutableIntStateOf(0) }
                            Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = if (short) 0.dp else 8.dp),
                                verticalAlignment = Alignment.CenterVertically) {
                                Column(Modifier.weight(1f)) {
                                    if (!short) Text("BIG / WATCHING DOT", fontSize=11.sp, color=colors.onSurfaceVariant, fontWeight=FontWeight.Medium)
                                    Text(when(page){"settings"->"设置";"services"->"服务中心";"tools"->"工具";else->"消息"}, fontSize = if (short) 21.sp else 24.sp,
                                        fontWeight = FontWeight.Bold, modifier = Modifier.semantics { heading() }.pointerInput(chatting){detectTapGestures(onDoubleTap={if(chatting)oldestRequest++})})
                                    if (chatting && !short) Text(when {
                                        state.paired == null -> "正在读取本机状态"
                                        !state.powered -> "已暂停 · 可在设置中开启"
                                        !state.paired -> "首次使用，请到设置配对"
                                        !state.allows("events:read") -> "无读取消息权限"
                                        online == null -> "正在连接"
                                        online -> "已连接"
                                        else -> "暂时离线 · 自动重试"
                                    }, style = MaterialTheme.typography.labelMedium,
                                        color = if (online == true && state.powered) colors.primary else colors.onSurfaceVariant)
                                }
                                if (chatting) TextButton(onClick={ select("services") }) { Text("返回服务中心") }
                                if (page=="services") {
                                    CompactConsoleButton("刷新", state.allows("events:read"), {refreshSignal++}, refresh=true)
                                }
                            }
                            if (chatting && state.paired == true && state.powered && !short) {
                                val realtimeState = WdMessagingService.state.value
                                if (!WdMessagingService.running) {
                                    TextButton(onClick = { select("settings") }) {
                                        Text("实时同步 · " + realtimeState.ifBlank { "查看设置" },
                                            style = MaterialTheme.typography.labelLarge, maxLines = 2,
                                            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                                    }
                                }
                            }
                            when(page){
                                "settings" -> Preferences(state,busy,actions,settingsScroll,inset,themeMode,changeTheme)
                                "services","tools" -> WdNativeConsole(state,page=="tools",inset,refreshSignal){ select("chat") }
                                else -> Conversation(state,actions,busy,inset,chatScroll,oldestRequest)
                            }
                        }
                        Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().onSizeChanged { dockPx = it.height }
                            .padding(horizontal = 12.dp, vertical = 6.dp), horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            if (error != null || success != null) {
                                Surface(shape = RoundedCornerShape(18.dp), color = if (error != null) colors.errorContainer else colors.primaryContainer) {
                                    Row(Modifier.padding(start = 14.dp, end = 4.dp).heightIn(min = 48.dp),
                                        verticalAlignment = Alignment.CenterVertically) {
                                        Text(error ?: success.orEmpty(), Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
                                            style = MaterialTheme.typography.bodyMedium)
                                        IconButton(onClick = if (error != null) actions.dismiss else actions.clearSuccess) {
                                            Icon(Icons.Default.Close, "关闭提示")
                                        }
                                    }
                                }
                            }
                            if (chatting) Composer(state, actions, draft, busy, short)
                            if (!keyboard) {
                                Glass(CircleShape, Modifier.clip(CircleShape).hazeEffect(haze) { backgroundColor = colors.background; blurRadius = 12.dp }) {
                                    Box(Modifier.widthIn(max = 480.dp).fillMaxWidth().padding(4.dp)) {
                                      val target = when(page) { "tools" -> 1f; "settings" -> 2f; else -> 0f }
                                      val progress = animateFloatAsState(target, tween(145), label = "Navigation")
                                      BoxWithConstraints(Modifier.matchParentSize()) {
                                          val step = constraints.maxWidth / 3f
                                          Box(Modifier.fillMaxWidth(1f/3f).fillMaxHeight()
                                              .offset { androidx.compose.ui.unit.IntOffset(kotlin.math.round(progress.value * step).toInt(), 0) }
                                              .background(Color(0xFF0078D4), CircleShape))
                                      }
                                      Row(Modifier.fillMaxWidth()) {
                                        TabItem(compactTabs, iconOnly, page=="services"||chatting, "服务", Icons.Default.Home) { select("services") }
                                        TabItem(compactTabs, iconOnly, page=="tools", "工具", Icons.Default.Build) { select("tools") }
                                        TabItem(compactTabs, iconOnly, settings, "设置", Icons.Default.Settings) { select("settings") }
                                      }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Glass(shape: androidx.compose.ui.graphics.Shape, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val c = MaterialTheme.colorScheme
    Surface(modifier = modifier, shape = shape, color = c.surfaceContainer.copy(alpha = .94f), shadowElevation = 6.dp,
        border = BorderStroke(1.dp, c.outline), content = content)
}

@Composable
private fun RowScope.TabItem(compact: Boolean, iconOnly: Boolean, active: Boolean, label: String, icon: ImageVector, click: () -> Unit) {
    val c = MaterialTheme.colorScheme
    Surface(onClick = click, shape = CircleShape, color = Color.Transparent,
        contentColor = if (active) Color.White else c.onSurfaceVariant,
        modifier = Modifier.weight(1f).semantics { selected = active; role = Role.Tab }) {
        Row(Modifier.heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterHorizontally)) {
            if (!compact || iconOnly) Icon(icon, if (iconOnly) label else null, Modifier.size(20.dp))
            if (!iconOnly) Text(label, fontWeight = FontWeight.SemiBold, fontSize=13.sp, maxLines=1, softWrap=false)
        }
    }
}

@Composable
private fun Conversation(state: Snapshot, actions: Actions, busy: Boolean, inset: Dp, scroll: LazyListState, oldestRequest:Int) {
    val c = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    var expanded by rememberSaveable { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    var day by rememberSaveable { mutableStateOf("") }
    var throughDay by rememberSaveable { mutableStateOf("") }
    var source by rememberSaveable { mutableStateOf("") }
    var latestRequest by rememberSaveable { mutableStateOf(0) }
    var kind by rememberSaveable { mutableStateOf("全部") }
    var selectedSeq by rememberSaveable { mutableStateOf<Long?>(null) }
    var phase by rememberSaveable { mutableStateOf("") }
    var classification by rememberSaveable { mutableStateOf("") }
    var extension by rememberSaveable { mutableStateOf("") }
    var direction by rememberSaveable { mutableStateOf("") }
    val filter = HistoryFilter(query,day,throughDay,kind,source,phase,classification,extension,direction)
    var pageSize by rememberSaveable { mutableIntStateOf(80) }
    val matching = remember(state.messages,filter,expanded) {
        if (!expanded) state.messages else state.messages.filter(filter::accepts)
    }
    val messages=matching.take(pageSize)
    val canLoadOlder=matching.size>pageSize || (state.hasOlder && state.allows("events:read"))
    LaunchedEffect(oldestRequest){if(oldestRequest>0&&messages.isNotEmpty())scroll.animateScrollToItem(messages.lastIndex)}
    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp), horizontalArrangement = Arrangement.SpaceBetween) {
        TextButton(onClick = { expanded = !expanded }) { Icon(Icons.Default.Search,null,Modifier.size(18.dp)); Spacer(Modifier.width(6.dp));Text(if (expanded) "收起筛选" else "筛选消息") }
        Row {
            if(canLoadOlder) TextButton(enabled=!state.olderLoading,onClick={
                if(matching.size>pageSize)pageSize+=80
                else {
                    pageSize+=80
                    actions.older()
                }
            }){Text(if(state.olderLoading)"正在加载…" else "加载更早")}
            IconButton(enabled=messages.isNotEmpty(),onClick={scope.launch{scroll.animateScrollToItem(messages.lastIndex)}}){Icon(Icons.Default.KeyboardArrowUp,"回到已加载最早消息")}
        }
    }
    if (expanded) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            OutlinedTextField(query, { query = it }, Modifier.weight(1f), singleLine = true, label = { Text("标题、正文或文件名") })
            OutlinedTextField(day, { day = it }, Modifier.weight(1f), singleLine = true, label = { Text("起始日期") })
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            OutlinedTextField(throughDay, { throughDay = it }, Modifier.weight(1f), singleLine = true, label = { Text("截止日期") })
            if(kind=="通知") OutlinedTextField(source,{source=it},Modifier.weight(1f),singleLine=true,label={Text("应用名或包名")})
        }
        Row(Modifier.fillMaxWidth().padding(horizontal=12.dp),horizontalArrangement=Arrangement.spacedBy(6.dp)){
            OutlinedTextField(extension,{extension=it},Modifier.weight(1f),singleLine=true,label={Text("文件格式")})
            listOf("发出","收到").forEach{d->FilterChip(direction==d,{direction=if(direction==d)"" else d},label={Text(d)})}
        }
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if(kind=="通知"){
                listOf("发布","更新","移除").forEach{label-> FilterChip(selected=phase==label,onClick={phase=if(phase==label)"" else label},label={Text(label)})}
                state.messages.filter{it.notification}.map{it.noticeType}.distinct().filter{it.isNotBlank()}.forEach{label-> FilterChip(selected=classification==label,onClick={classification=if(classification==label)"" else label},label={Text(label)})}
            }
            listOf("全部","文字","图片","附件","通知").forEach { label ->
                FilterChip(selected = kind == label, onClick = { kind = label }, label = { Text(label) })
            }
        }
    }
    LaunchedEffect(expanded,selectedSeq,filter,latestRequest,messages.isEmpty()) {
        if(messages.isNotEmpty()){
            if(expanded||selectedSeq==null) scroll.scrollToItem(0)
            else {
                val index=messages.indexOfFirst{it.seq==selectedSeq}
                if(index>=0) scroll.scrollToItem(index)
            }
        }
    }
    val newest = messages.firstOrNull()?.seq
    LaunchedEffect(newest) {
        if (newest != null && selectedSeq == null && scroll.firstVisibleItemIndex <= 1) scroll.scrollToItem(0)
    }
    if(state.historyLoading && messages.isNotEmpty()) Text("历史正在后台加载，搜索结果可能暂不完整",Modifier.padding(horizontal=16.dp),style=MaterialTheme.typography.labelSmall,color=c.onSurfaceVariant)
    if(state.historyReadFailed && messages.isNotEmpty()) Text("部分历史暂无法读取，已保留有效记录",Modifier.padding(horizontal=16.dp),style=MaterialTheme.typography.labelSmall,color=c.onSurfaceVariant)
    if (messages.isEmpty()) {
        Box(Modifier.fillMaxSize().padding(bottom = inset, start = 24.dp, end = 24.dp), contentAlignment = Alignment.Center) {
            Text(if(state.historyLoading) "历史仍在加载，暂未找到记录" else if(state.historyReadFailed) "部分历史无法读取，暂未找到记录" else if (expanded) "没有匹配记录" else if (state.paired == false) "在设置中配对 Big，开始对话。" else "暂无本地消息", color = c.onSurfaceVariant)
        }
    } else Box(Modifier.fillMaxSize()) { LazyColumn(
        state = scroll, modifier = Modifier.fillMaxSize(), reverseLayout = true,
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 16.dp, bottom = inset),
        verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.Bottom)
    ) {
        items(messages, key = { it.seq }, contentType = { it.file }) { message ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = if (message.outgoing) Arrangement.End else Arrangement.Start) {
                Surface(
                    modifier = Modifier.fillMaxWidth(.85f).wrapContentWidth(if (message.outgoing) Alignment.End else Alignment.Start),
                    color = if (message.outgoing) Color(0xFF0078D4) else c.surfaceVariant, border=if(message.outgoing)null else BorderStroke(1.dp,c.outlineVariant),
                    contentColor = if (message.outgoing) Color.White else c.onSurface,
                    shape = RoundedCornerShape(21.dp, 21.dp, if (message.outgoing) 5.dp else 21.dp, if (message.outgoing) 21.dp else 5.dp)
                ) {
                    Column(Modifier.padding(horizontal = 16.dp, vertical = 11.dp)) {
                        if(message.notification){
                            val icon=remember(message.rgba32){runCatching {
                                require(message.rgba32.length==5464)
                                val raw=android.util.Base64.decode(message.rgba32,android.util.Base64.NO_WRAP)
                                require(raw.size==4096)
                                val pixels=IntArray(1024){i-> android.graphics.Color.argb(raw[4*i+3].toInt() and 255,raw[4*i].toInt() and 255,raw[4*i+1].toInt() and 255,raw[4*i+2].toInt() and 255)}
                                android.graphics.Bitmap.createBitmap(pixels,32,32,android.graphics.Bitmap.Config.ARGB_8888).asImageBitmap()
                            }.getOrNull()}
                            Row(verticalAlignment=Alignment.CenterVertically,horizontalArrangement=Arrangement.spacedBy(10.dp)){
                                if(icon!=null) Image(icon,null,Modifier.size(36.dp).clip(RoundedCornerShape(9.dp)))
                                else Icon(Icons.Default.Notifications,"应用图标",Modifier.size(32.dp))
                                Column(Modifier.weight(1f)){
                                    Text(message.appLabel.ifBlank{"应用名称未获取"},style=MaterialTheme.typography.titleSmall,fontWeight=FontWeight.SemiBold)
                                    if(message.at>0)Text(java.text.SimpleDateFormat("yyyy-MM-dd HH:mm:ss",java.util.Locale.ROOT).format(java.util.Date(message.at*1000)),style=MaterialTheme.typography.labelSmall)
                                }
                            }
                            Row(Modifier.padding(top=6.dp),horizontalArrangement=Arrangement.spacedBy(6.dp)){
                                listOf(message.noticeType,message.noticeState).filter{it.isNotBlank()}.forEach{tag->Surface(shape=RoundedCornerShape(20.dp),border=BorderStroke(1.dp,c.outlineVariant),color=Color.Transparent){Text(tag,Modifier.padding(horizontal=8.dp,vertical=3.dp),style=MaterialTheme.typography.labelSmall)}}
                            }
                            if(message.noticeTitle.isNotBlank())Text(message.noticeTitle,Modifier.padding(top=6.dp),style=MaterialTheme.typography.titleSmall)
                        }
                        if (message.at > 0 && !message.notification) Text(java.text.SimpleDateFormat("yyyy-MM-dd HH:mm:ss",java.util.Locale.ROOT).format(java.util.Date(message.at*1000)), style = MaterialTheme.typography.labelSmall)
                        if (expanded) TextButton(colors = ButtonDefaults.textButtonColors(contentColor = LocalContentColor.current), onClick = { selectedSeq = message.seq; expanded = false }) { Text("定位原消息", color = LocalContentColor.current) }
                        SelectionContainer { Text((if(message.file)"附件 · " else "")+message.body,Modifier.padding(top=if(message.notification)6.dp else 0.dp)) }
                        if(message.notification&&message.sourceApp.isNotBlank()){
                            var detail by remember(message.seq){mutableStateOf(false)}
                            TextButton(onClick={detail=!detail}){Text(if(detail)"收起详细信息" else "详细信息",style=MaterialTheme.typography.labelSmall)}
                            if(detail){Text("应用名称："+message.appLabel.ifBlank{"未获取"},style=MaterialTheme.typography.labelSmall);Text("包名："+message.sourceApp,style=MaterialTheme.typography.labelSmall)}
                        }
                        if (message.file && !message.outgoing) TextButton(
                            enabled = !busy && state.allows("file:read"), onClick = { actions.pick(message) }
                        ) { Text("保存附件") }
                    }
                }
            }
        }
    }
    if(scroll.firstVisibleItemIndex>0){
        Surface(Modifier.align(Alignment.BottomEnd).padding(end=16.dp,bottom=inset+10.dp),shape=CircleShape,color=c.surfaceContainerHighest,shadowElevation=4.dp,border=BorderStroke(1.dp,c.outlineVariant)){
            IconButton(onClick={expanded=false;selectedSeq=null;latestRequest++;scope.launch{scroll.animateScrollToItem(0)}}){Icon(Icons.Default.KeyboardArrowDown,"回到最新消息")}
        }
    }
    }
}

@Composable
private fun Composer(state: Snapshot, actions: Actions, draft: String, busy: Boolean, short: Boolean) {
    val c = MaterialTheme.colorScheme
    val allowed = state.allows("message:write")
    Surface(shape = RoundedCornerShape(29.dp), color = c.surfaceContainerHighest,
        border = BorderStroke(1.dp, c.outline)) {
        Row(Modifier.fillMaxWidth().padding(5.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(enabled = !busy && state.allows("file:write"), onClick = { actions.pick(null) }) {
                Icon(Icons.Default.Add, "发送文件，最大 8 MiB")
            }
            BasicTextField(
                value = draft, onValueChange = { if (it.length <= 4096) actions.edit(it) },
                modifier = Modifier.weight(1f).heightIn(min = 48.dp).semantics { contentDescription = "发送给 Big" },
                enabled = allowed, maxLines = if (short) 1 else 4,
                textStyle = MaterialTheme.typography.bodyLarge.copy(color = c.onSurface), cursorBrush = SolidColor(c.primary),
                decorationBox = { inner ->
                    Box(Modifier.padding(vertical = 10.dp), contentAlignment = Alignment.CenterStart) {
                        if (draft.isEmpty()) Text(if (allowed) "发送给 Big" else "暂不可发送", color = c.onSurfaceVariant)
                        inner()
                    }
                }
            )
            FilledIconButton(enabled = !busy && allowed && draft.isNotBlank(), onClick = actions.send,
                modifier = Modifier.size(48.dp)) { Icon(Icons.AutoMirrored.Filled.Send, "发送") }
        }
    }
}

