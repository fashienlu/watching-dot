package dev.watchingdot.wd_android

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.*

@Composable
internal fun Preferences(state: Snapshot, busy: Boolean, actions: Actions, scroll: ScrollState, inset: Dp) {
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
                Switch(checked = state.powered, enabled = !busy && state.paired != null,
                    onCheckedChange = { if (it) actions.power(true) else confirm = true })
            }
            HorizontalDivider()
            Text(when (state.paired) {
                true -> if (state.powered) "已配对 Big · 自动更新消息" else "已配对 Big"
                false -> "尚未配对 Big"
                null -> "正在读取配对状态"
            })
            if (state.paired == false) Button(enabled = state.powered && !busy, onClick = actions.pair) { Text("配对 Big") }
            Text("每个文件最大 8 MiB。点击输入框左侧的加号，手动选择本机文件。", color = c.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium)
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
    Surface(shape = RoundedCornerShape(22.dp), color = MaterialTheme.colorScheme.surfaceVariant,
        contentColor = MaterialTheme.colorScheme.onSurface, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp), content = body)
    }
}
