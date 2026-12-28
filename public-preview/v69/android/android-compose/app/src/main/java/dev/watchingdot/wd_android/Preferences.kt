package dev.watchingdot.wd_android

import kotlinx.coroutines.launch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.*

@Composable
internal fun Preferences(state: Snapshot, busy: Boolean, actions: Actions, scroll: ScrollState, inset: Dp, themeMode:String?=null, changeTheme:((String)->Unit)?=null) {
    val c = MaterialTheme.colorScheme
    var confirm by remember { mutableStateOf(false) }
    if (confirm) AlertDialog(
        onDismissRequest = { confirm = false }, title = { Text("关闭 WD？") },
        text = { Text("关闭后停止同步并暂停新的操作。系统授权保留，可在这里重新开启。") },
        confirmButton = { TextButton(onClick = { confirm = false; actions.power(false) }) { Text("确认关闭", color = c.error) } },
        dismissButton = { TextButton(onClick = { confirm = false }) { Text("取消") } }
    )
    Column(Modifier.fillMaxSize().verticalScroll(scroll).padding(18.dp, 20.dp, 18.dp, inset),
        verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Group("Watching Dot") {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(if (state.powered) "同步已开启" else "同步已暂停", Modifier.weight(1f))
                Switch(checked = state.powered, enabled = state.masterSwitchEnabled(busy),
                    onCheckedChange = { if (it) actions.power(true) else confirm = true })
            }
            HorizontalDivider()
            Text(when (state.paired) {
                true -> if (state.powered) "已配对 Big · 自动更新消息" else "已配对 Big"
                false -> "尚未配对 Big"
                null -> if(state.pairReadFailed) "本地配对状态无法读取，保留原记录并自动重试" else "正在读取配对状态"
            })
            if(state.historyReadFailed) Text("部分历史消息暂无法读取，保留原记录；不影响开关与配对状态。",color=c.onSurfaceVariant)
            if (state.paired == false) Button(enabled = state.powered && !busy, onClick = actions.pair) { Text("配对 Big") }
            Text("每个文件最大 8 MiB。点击输入框左侧的加号，手动选择本机文件。", color = c.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium)
        }
        if(themeMode!=null && changeTheme!=null)Group("外观"){
            var menu by remember{mutableStateOf(false)}
            val modes=listOf("system" to "跟随系统","light" to "浅色","dark" to "深色 AMOLED")
            Row(verticalAlignment=Alignment.CenterVertically,horizontalArrangement=Arrangement.spacedBy(8.dp)){
                Text("颜色模式",fontSize=14.sp)
                Box{
                    CompactConsoleButton(modes.firstOrNull{it.first==themeMode}?.second?:"跟随系统",true,{menu=true})
                    DropdownMenu(expanded=menu,onDismissRequest={menu=false}){
                        for((mode,label) in modes)DropdownMenuItem(text={Text(label,fontWeight=if(themeMode==mode)FontWeight.SemiBold else FontWeight.Normal)},onClick={menu=false;changeTheme(mode)})
                    }
                }
            }
        }
        Group("WD 业务通知") {
            val context=androidx.compose.ui.platform.LocalContext.current
            val scope=rememberCoroutineScope()
            var qa by remember { mutableStateOf("") }
            var testing by remember { mutableStateOf(false) }
            TextButton(enabled=state.post && state.powered && !testing,onClick={
                testing=true
                scope.launch {
                    try { WdNotices.localTest(context.applicationContext){qa=it} }
                    finally { testing=false }
                }
            }) { Text("测试实时通知 · 8 秒，不操作主屏") }
            if(qa.isNotEmpty())Text(qa)
            var info by remember { mutableStateOf("") }
            val lifecycle=androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
            val connection by WdMessagingService.state
            Text("跨设备消息 · $connection")
            var gate by remember { mutableStateOf(WdRealtimeChoice.Gate.UNKNOWN) }
            var running by remember { mutableStateOf(WdMessagingService.running) }
            var checking by remember { mutableStateOf(false) }
            var syncInfo by remember { mutableStateOf("") }
            LaunchedEffect(context) {
                while(isActive){
                    gate=withContext(Dispatchers.IO){WdRealtimeChoice.gate(context.applicationContext)}
                    running=WdMessagingService.running
                    delay(1500)
                }
            }
            if(!running)Text("未开启时，后台接收可能延迟。开启后会显示常驻同步通知，可随时停止。")
            Text(if(running)"实时同步正在运行" else gate.reason,color=if(running||gate==WdRealtimeChoice.Gate.READY)c.onSurface else c.onSurfaceVariant)
            Button(enabled=!checking,onClick={
                checking=true;syncInfo=""
                scope.launch{
                    try{
                        if(WdMessagingService.running){withContext(Dispatchers.IO){WdMessagingService.stop(context)};syncInfo="已请求停止实时同步"}
                        else {
                            val fresh=withContext(Dispatchers.IO){WdRealtimeChoice.gate(context.applicationContext)}
                            gate=fresh
                            if(WdRealtimeChoice.canStart(fresh) && lifecycle.currentState.isAtLeast(androidx.lifecycle.Lifecycle.State.RESUMED)) {
                                WdMessagingService.start(context,fresh)
                                syncInfo=""
                            } else syncInfo=if(WdRealtimeChoice.canStart(fresh))"请返回前台重新开启" else fresh.reason
                        }
                    }catch(_:Exception){
                        syncInfo="系统未确认，请在应用前台重试"
                    }finally{running=WdMessagingService.running;checking=false}
                }
            }){Text(if(running)"停止实时同步" else "开启实时同步")}
            if(!running) when(gate){
                WdRealtimeChoice.Gate.PAUSED -> TextButton(onClick={actions.power(true)}){Text("开启 WD 总开关")}
                WdRealtimeChoice.Gate.LISTENER, WdRealtimeChoice.Gate.OWNER -> TextButton(onClick={actions.permission(true)}){Text("管理通知读取权限")}
                WdRealtimeChoice.Gate.NOTIFICATIONS -> TextButton(onClick={actions.permission(false)}){Text("管理通知显示权限")}
                WdRealtimeChoice.Gate.CHANNEL_BLOCKED -> TextButton(onClick={
                    val intent=android.content.Intent(android.provider.Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
                        .putExtra(android.provider.Settings.EXTRA_APP_PACKAGE,context.packageName)
                        .putExtra(android.provider.Settings.EXTRA_CHANNEL_ID,WdRealtimeChoice.CHANNEL)
                    runCatching{context.startActivity(intent)}.onFailure{actions.permission(false)}
                }){Text("管理跨设备消息同步通知渠道")}
                WdRealtimeChoice.Gate.UNPAIRED -> TextButton(onClick=actions.pair){Text("配对 Big")}
                WdRealtimeChoice.Gate.NO_READ_SCOPE -> Text("请在 Big 的设备管理中核对现有配对授权。")
                else -> {}
            }
            if(syncInfo.isNotEmpty())Text(syncInfo,color=c.onSurfaceVariant)
            if(android.os.Build.VERSION.SDK_INT>=26) {
                WdNotices.channels.forEach { (id,name) ->
                    TextButton(onClick={if(!WdNotices.settings(context,id))actions.permission(false)}) { Text("设置 · "+name) }
                }
            }
            if(android.os.Build.VERSION.SDK_INT>=36) TextButton(onClick={
                if(!WdNotices.settings(context,"promotion"))actions.permission(false)
            }) { Text("实时活动提升设置") }
            Text("仅授权已配对的 Big 在 60 秒内开启一次主屏使用提示。此操作不授权控制屏幕。")
            var task by remember { mutableStateOf("") }
            OutlinedTextField(task,{task=it.take(320);info=""},label={Text("本次任务，与 Big 发送的内容一致")})
            LaunchedEffect(info){if(info.length==32){kotlinx.coroutines.delay(60000);info="会话码已过期"}}
            TextButton(enabled=task.isNotBlank() && state.post && state.allows("message:write") && state.allows("events:read"),onClick={
                info=runCatching { WdClient.arm(context,task.trim()) }.getOrDefault("授权不可用")
            }) { Text("生成一次性通知会话码") }
            if(info.isNotEmpty())androidx.compose.foundation.text.selection.SelectionContainer { Text(info) }
        }
        Group("系统通知") {
            Text(when (state.listener) {
                "listener-ready" -> "监听已连接"
                "waiting-for-listener" -> "已授权，等待系统连接监听器"
                "permission-required" -> "尚未授权读取系统通知"
                "handover-required" -> "等待旧版通知监听停用"
                "paused" -> "已暂停转发"
                else -> "正在读取授权状态"
            })
            if (state.overflow) Text("转发队列已满或写入失败，部分通知未入队。", color = c.error)
            TextButton(onClick = { actions.permission(true) }) { Text("管理通知读取权限") }
            HorizontalDivider()
            Text(if (state.post) "允许显示 WD 通知" else "尚未允许显示 WD 通知")
            TextButton(onClick = { actions.permission(false) }) { Text("管理通知显示权限") }
        }
    }
}

@Composable
private fun Group(title: String, body: @Composable ColumnScope.() -> Unit) {
    Text(title, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
    Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surfaceVariant, border=BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        contentColor = MaterialTheme.colorScheme.onSurface, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp), content = body)
    }
}



