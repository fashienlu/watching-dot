package dev.watchingdot.wd_android

import android.content.Context
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.security.SecureRandom

/** Same v33.6 notice templates and device ACK semantics; never initiates screen control. */
@Composable internal fun NativeNoticeComposer(c:Context,state:Snapshot,busy:Boolean,execute:(String,suspend ()->Unit)->Unit){
    val templates=remember{runCatching{JSONArray(c.assets.open("wd-notices.json").bufferedReader().use{it.readText()})}.getOrElse{JSONArray()}}
    val rows=(0 until templates.length()).mapNotNull{templates.optJSONObject(it)}
    if(rows.isEmpty())return
    var shown by remember{mutableStateOf(false)}
    var choice by remember{mutableStateOf(rows.first())}
    var title by remember{mutableStateOf(choice.optString("title"))}
    var body by remember{mutableStateOf(choice.optString("body"))}
    var code by remember{mutableStateOf("")}
    var progress by remember{mutableIntStateOf(0)}
    var silent by remember{mutableStateOf(false)}
    var active by remember{mutableStateOf<JSONObject?>(null)}
    var picture by remember{mutableStateOf("")}
    var result by remember{mutableStateOf("")}
    val kind=choice.optString("kind")
    val live=kind in setOf("live","qa")
    TextButton(onClick={shown=!shown}){Text(if(shown)"收起通知模板" else "发送 WD 通知")}
    if(!shown)return
    var menu by remember{mutableStateOf(false)}
    Box{OutlinedButton(enabled=active==null&&!busy,onClick={menu=true}){Text(choice.optString("label"))};DropdownMenu(menu,{menu=false}){for(t in rows)DropdownMenuItem(text={Text(t.optString("label"))},onClick={choice=t;title=t.optString("title");body=t.optString("body");code="";picture="";menu=false})}}
    if(kind=="live")OutlinedTextField(code,{code=it.take(32)},label={Text("设置中授权的单次通知会话码")},enabled=active==null&&!busy,singleLine=true)
    OutlinedTextField(title,{title=it.take(80)},label={Text("标题")},enabled=!busy&&!live&&kind!="chat")
    OutlinedTextField(body,{body=it.take(if(kind=="long")4000 else 320)},label={Text("正文")},enabled=!busy&&kind!="qa"&&!(live&&active!=null))
    if(kind=="picture"){
        val images=remember(state.messages){noticeImageChoices(state.messages)}
        var picking by remember{mutableStateOf(false)}
        val selected=images.firstOrNull{it.fileId==picture}
        Box{
            OutlinedButton(enabled=!busy&&images.isNotEmpty(),onClick={picking=true}){Text(selected?.body?:"选择 Big 已发送的图片")}
            DropdownMenu(picking,{picking=false}){
                for(image in images)DropdownMenuItem(text={Text(image.body)},onClick={picture=image.fileId;picking=false})
            }
        }
        if(images.isEmpty())Text("暂无已接收图片，请先从 Big 发送图片。",style=MaterialTheme.typography.bodySmall)
        if(picture.isNotEmpty()&&selected==null){LaunchedEffect(picture){picture=""}}
    }
    if(kind=="progress"){Text("进度 $progress %");Slider(value=progress.toFloat(),onValueChange={progress=it.toInt()},valueRange=0f..100f,enabled=!busy)}
    Row{Checkbox(checked=silent,onCheckedChange={silent=it},enabled=active==null&&!busy);Text("静音")}
    Text("发送对象：本机 Flip 2；所有操作必须等待设备确认，不触发主屏控制。",style=MaterialTheme.typography.bodySmall)
    val valid=title.isNotBlank()&&body.isNotBlank()&&(kind!="picture"||noticeImageChoices(state.messages).any{it.fileId==picture})&&(kind!="live"||code.matches(Regex("[a-f0-9]{32}")))
    val ops=if(active==null)listOf("begin") else listOf("update","end","cancel","fail")
    Row(horizontalArrangement=Arrangement.spacedBy(4.dp)){for(op in ops)TextButton(enabled=valid&&!busy,onClick={
        val previous=active
        if(previous!=null&&System.currentTimeMillis()/1000-previous.optLong("issued")>45){active=null;result="本地租约已过期；请重新核对";return@TextButton}
        execute("发送通知"){
            val sid=previous?.optString("sid")?:if(kind=="live")code else ByteArray(16).also{SecureRandom().nextBytes(it)}.joinToString(""){"%02x".format(it.toInt() and 255)}
            val cmd=JSONObject().put("kind",kind).put("sid",sid).put("rev",(previous?.optInt("rev")?:0)+1).put("op",op).put("issued",System.currentTimeMillis()/1000)
                .put("title",title.trim()).put("body",body.trim()).put("silent",silent).put("progress",if(kind=="progress")progress else -1).put("picture",if(kind=="picture")picture else "")
            val ack=withContext(Dispatchers.IO){WdClient.consoleNotice(c,cmd)}
            result="设备回执："+ack.optString("status")
            if(ack.optBoolean("ok"))active=if(choice.optBoolean("ongoing")&&ack.optString("status")!="removed")cmd else null
        }
    }){Text(when(op){"begin"->"发送";"update"->"更新";"end"->"结束";"cancel"->"取消";else->"失败"})}}
    if(result.isNotBlank())Text(result)
}
