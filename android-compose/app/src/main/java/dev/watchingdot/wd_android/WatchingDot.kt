package dev.watchingdot.wd_android

import androidx.activity.compose.BackHandler
import androidx.compose.animation.animateColorAsState
import dev.chrisbanes.haze.*
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.*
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
    val permission: (Boolean) -> Unit, val dismiss: () -> Unit, val clearSuccess: () -> Unit
)

private val light = lightColorScheme(
    primary = Color(0xFF1769DC), onPrimary = Color.White, background = Color.White, surface = Color.White,
    onSurface = Color(0xFF13243C), surfaceVariant = Color(0xFFF0F4FA), onSurfaceVariant = Color(0xFF50647D),
    secondaryContainer = Color(0xFFE1EFFF), onSecondaryContainer = Color(0xFF0E54B3),
    primaryContainer = Color(0xFFE1EFFF), onPrimaryContainer = Color(0xFF0E54B3), outlineVariant = Color(0xFFD8E4F2)
)
private val night = darkColorScheme(
    primary = Color(0xFF97C5FF), onPrimary = Color(0xFF0A2648), background = Color(0xFF0C1421),
    surface = Color(0xFF111D2C), onSurface = Color(0xFFF2F7FF), surfaceVariant = Color(0xFF233145),
    onSurfaceVariant = Color(0xFFB4C3D7), secondaryContainer = Color(0xFF294975), onSecondaryContainer = Color(0xFFE2EEFF),
    primaryContainer = Color(0xFF294975),
    onPrimaryContainer = Color(0xFFE2EEFF), outlineVariant = Color(0xFF405269)
)

@Composable
internal fun WatchingDot(
    state: Snapshot, online: Boolean?, busy: Boolean, draft: String, error: String?, success: String?,
    actions: Actions, dark: Boolean = isSystemInDarkTheme(), initialSettings: Boolean = false,
    initialDrawer: Boolean = false
) {
    val colors = if (dark) night else light
    MaterialTheme(colorScheme = colors) {
        val drawer = rememberDrawerState(if (initialDrawer) DrawerValue.Open else DrawerValue.Closed)
        val scope = rememberCoroutineScope()
        val focus = LocalFocusManager.current
        var settings by rememberSaveable { mutableStateOf(initialSettings) }
        val haze = remember { HazeState() }
        val chatScroll = rememberLazyListState()
        val settingsScroll = rememberScrollState()
        var dockPx by remember { mutableIntStateOf(0) }
        val density = LocalDensity.current
        val measured = with(density) { dockPx.toDp() }
        val keyboard = WindowInsets.ime.getBottom(density) > 0
        fun select(next: Boolean) {
            focus.clearFocus()
            settings = next
            if (drawer.isOpen) scope.launch { drawer.close() }
        }
        BackHandler(settings && drawer.isClosed) { select(false) }
        LaunchedEffect(success) {
            if (success != null) { delay(3200); actions.clearSuccess() }
        }
        Surface(color = colors.background, modifier = Modifier.fillMaxSize()) {
            ModalNavigationDrawer(
                drawerState = drawer, gesturesEnabled = !keyboard,
                drawerContent = {
                    ModalDrawerSheet(
                        modifier = Modifier.widthIn(max = 320.dp).fillMaxWidth(.85f),
                        drawerContainerColor = colors.surface.copy(alpha = .97f)
                    ) {
                        Column(Modifier.verticalScroll(rememberScrollState()).padding(16.dp)) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Text("Watching Dot", Modifier.weight(1f), fontSize = 23.sp, fontWeight = FontWeight.Bold)
                                IconButton(onClick = { scope.launch { drawer.close() } }) {
                                    Icon(Icons.Default.Close, "关闭菜单")
                                }
                            }
                            Spacer(Modifier.height(28.dp))
                            NavigationDrawerItem(label = { Text("与 Big 的对话") }, selected = !settings,
                                icon = { Icon(Icons.Default.Home, null) }, onClick = { select(false) })
                            NavigationDrawerItem(label = { Text("设置") }, selected = settings,
                                icon = { Icon(Icons.Default.Settings, null) }, onClick = { select(true) })
                        }
                    }
                }
            ) {
                BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding().imePadding(), contentAlignment = Alignment.TopCenter) {
                    val short = maxHeight < 400.dp
                    val minimum = (if (settings) 0.dp else 58.dp) +
                        (if (keyboard || short) 0.dp else 64.dp) +
                        (if (error != null || success != null) 56.dp else 0.dp) + 12.dp
                    val inset = maxOf(minimum, measured) + 12.dp
                    Box(Modifier.widthIn(max = 760.dp).fillMaxSize()) {
                        Column(Modifier.fillMaxSize().hazeSource(haze)) {
                            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = if (short) 0.dp else 8.dp),
                                verticalAlignment = Alignment.CenterVertically) {
                                IconButton(onClick = { focus.clearFocus(); scope.launch { drawer.open() } }) {
                                    Icon(Icons.Default.Menu, "打开菜单")
                                }
                                Column(Modifier.weight(1f).padding(horizontal = 4.dp)) {
                                    Text(if (settings) "设置" else "Big", fontSize = if (short) 21.sp else 30.sp,
                                        fontWeight = FontWeight.Bold, modifier = Modifier.semantics { heading() })
                                    if (!settings && !short) Text(when {
                                        state.paired == null -> "正在读取本机状态"
                                        !state.powered -> "已暂停 · 可在设置中开启"
                                        !state.paired -> "首次使用，请到设置配对"
                                        !state.allows("events:read") -> "无读取消息权限"
                                        online == null -> "正在连接"
                                        online -> "已连接 · 自动更新"
                                        else -> "暂时离线 · 自动重试"
                                    }, style = MaterialTheme.typography.labelMedium,
                                        color = if (online == true && state.powered) colors.primary else colors.onSurfaceVariant)
                                }
                                if (!settings) {
                                    IconButton(enabled = !busy && state.allows("events:read"), onClick = actions.pull) {
                                        Icon(Icons.Default.Refresh, "刷新")
                                    }
                                }
                            }
                            HorizontalDivider()
                            if (settings) Preferences(state, busy, actions, settingsScroll, inset)
                            else Conversation(state, actions, busy, inset, chatScroll)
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
                            if (!settings) Composer(state, actions, draft, busy, short)
                            if (!keyboard && !short) {
                                Glass(CircleShape, Modifier.clip(CircleShape).hazeEffect(haze) { backgroundColor = colors.background; blurRadius = 12.dp }) {
                                    Row(Modifier.padding(4.dp)) {
                                        TabItem(!settings, "聊天", Icons.Default.Home) { select(false) }
                                        TabItem(settings, "设置", Icons.Default.Settings) { select(true) }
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
    Surface(modifier = modifier, shape = shape, color = c.surface.copy(alpha = .89f), shadowElevation = 6.dp,
        border = BorderStroke(1.dp, c.outlineVariant), content = content)
}

@Composable
private fun TabItem(active: Boolean, label: String, icon: ImageVector, click: () -> Unit) {
    val c = MaterialTheme.colorScheme
    Surface(onClick = click, shape = CircleShape, color = animateColorAsState(if (active) c.primaryContainer else Color.Transparent, label = "tab").value,
        contentColor = if (active) c.onPrimaryContainer else c.onSurfaceVariant,
        modifier = Modifier.semantics { selected = active; role = Role.Tab }) {
        Row(Modifier.heightIn(min = 48.dp).padding(horizontal = 18.dp), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Icon(icon, null, Modifier.size(20.dp))
            Text(label, fontWeight = FontWeight.SemiBold)
        }
    }
}

@Composable
private fun Conversation(state: Snapshot, actions: Actions, busy: Boolean, inset: Dp, scroll: LazyListState) {
    val c = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    var expanded by rememberSaveable { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    var day by rememberSaveable { mutableStateOf("") }
    var kind by rememberSaveable { mutableStateOf("全部") }
    var selectedSeq by rememberSaveable { mutableStateOf<Long?>(null) }
    var phase by rememberSaveable { mutableStateOf("") }
    var classification by rememberSaveable { mutableStateOf("") }
    val messages = remember(state.messages, query, day, kind, expanded,phase,classification) {
        if (!expanded) state.messages else state.messages.filter { it.matches(query, day, kind) && (kind!="通知" || ((phase=="" || phase==it.noticeState) && (classification=="" || classification==it.noticeType))) }
    }
    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp), horizontalArrangement = Arrangement.SpaceBetween) {
        TextButton(onClick = { expanded = !expanded }) { Text(if (expanded) "结束搜索" else "查找记录") }
        TextButton(onClick = {
            expanded = false
            selectedSeq = null
            scope.launch { scroll.scrollToItem(0) }
        }) { Text("回到最新") }
    }
    if (expanded) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            OutlinedTextField(query, { query = it }, Modifier.weight(1f), singleLine = true, label = { Text("正文或文件名") })
            OutlinedTextField(day, { day = it }, Modifier.weight(1f), singleLine = true, label = { Text("年-月-日") })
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
    LaunchedEffect(expanded, selectedSeq, query, kind, day) {
        if (expanded) scroll.scrollToItem(0)
        else selectedSeq?.let { seq ->
            val index = messages.indexOfFirst { it.seq == seq }
            if (index >= 0) scroll.scrollToItem(index)
        }
    }
    val newest = messages.firstOrNull()?.seq
    LaunchedEffect(newest) {
        if (selectedSeq == null && scroll.firstVisibleItemIndex <= 1) scroll.scrollToItem(0)
    }
    if (messages.isEmpty()) {
        Box(Modifier.fillMaxSize().padding(bottom = inset, start = 24.dp, end = 24.dp), contentAlignment = Alignment.Center) {
            Text(if (expanded) "没有匹配记录" else if (state.paired == false) "在设置中配对 Big，开始对话。" else "暂无本地消息", color = c.onSurfaceVariant)
        }
    } else LazyColumn(
        state = scroll, modifier = Modifier.fillMaxSize(), reverseLayout = true,
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 16.dp, bottom = inset),
        verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.Bottom)
    ) {
        items(messages, key = { it.seq }, contentType = { it.file }) { message ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = if (message.outgoing) Arrangement.End else Arrangement.Start) {
                Surface(
                    modifier = Modifier.fillMaxWidth(.85f).wrapContentWidth(if (message.outgoing) Alignment.End else Alignment.Start),
                    color = if (message.outgoing) c.primary else c.surfaceVariant,
                    contentColor = if (message.outgoing) c.onPrimary else c.onSurface,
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
                            Row(verticalAlignment=Alignment.CenterVertically,horizontalArrangement=Arrangement.spacedBy(6.dp)){
                                if(icon!=null) Image(icon,null,Modifier.size(26.dp))
                                Text(listOf(message.sourceApp,message.noticeType,message.noticeState).filter{it.isNotBlank()}.joinToString(" · "),style=MaterialTheme.typography.labelMedium)
                            }
                            if(message.noticeTitle.isNotBlank()) Text(message.noticeTitle,style=MaterialTheme.typography.titleSmall)
                        }
                        if (message.at > 0) Text(java.text.SimpleDateFormat("yyyy-MM-dd HH:mm:ss",java.util.Locale.ROOT).format(java.util.Date(message.at*1000)), style = MaterialTheme.typography.labelSmall)
                        if (expanded) TextButton(onClick = { selectedSeq = message.seq; expanded = false }) { Text("定位原消息", color = LocalContentColor.current) }
                        SelectionContainer { Text((if (message.file) "附件 · " else "") + message.body) }
                        if (message.file && !message.outgoing) TextButton(
                            enabled = !busy && state.allows("file:read"), onClick = { actions.pick(message) }
                        ) { Text("保存附件") }
                    }
                }
            }
        }
    }
}

@Composable
private fun Composer(state: Snapshot, actions: Actions, draft: String, busy: Boolean, short: Boolean) {
    val c = MaterialTheme.colorScheme
    val allowed = state.allows("message:write")
    Glass(RoundedCornerShape(29.dp)) {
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
