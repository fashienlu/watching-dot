package dev.watchingdot.wd_android

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

internal class NativeProxyOptions(val status:JSONObject){
    private fun JSONArray?.values()=if(this==null) emptyList() else
        (0 until length()).mapNotNull{opt(it) as? String}.filter{it.isNotBlank()}.distinct()
    val config=status.optJSONObject("config")?:JSONObject()
    val catalog=(status.optJSONArray("availableModels")?:status.optJSONArray("supportedModels")).values()
    val enabled=(config.optJSONArray("enabledModels")?:status.optJSONArray("supportedModels")).values()
    val model=config.optString("defaultModel")
    val effort=config.optString("defaultEffort",config.optJSONObject("effortByModel")?.optString(model,"low")?:"low")
    val editable=status.optJSONArray("availableModels")!=null&&config.optJSONArray("enabledModels")!=null&&model in enabled
    fun capabilities(id:String)=status.optJSONObject("modelCapabilities")?.optJSONArray(id)?.values()?:listOf("low","medium","high","xhigh")
    val efforts=status.optJSONArray("efforts")?.values()?.filter{e->enabled.all{e in capabilities(it)}}?:listOf("low")
    fun modified(field:String,value:Any)=JSONObject(config.toString()).put(field,value)
}

@Composable private fun ProxyChoice(label:String,value:String,options:List<String>,active:Boolean,choose:(String)->Unit){
    var open by remember{mutableStateOf(false)}
    Box{
        OutlinedButton(enabled=active&&options.isNotEmpty(),onClick={open=true}){Text("$label · $value ▾")}
        DropdownMenu(open,{open=false}){for(option in options)DropdownMenuItem(text={Text(option)},onClick={open=false;if(option!=value)choose(option)})}
    }
}

@Composable internal fun NativeProxySettings(status:JSONObject,busy:Boolean,save:(String,JSONObject)->Unit){
    val options=remember(status){NativeProxyOptions(status)}
    val active=options.editable&&!busy
    with(options){
        Text("模型与运行设置",style=MaterialTheme.typography.titleMedium)
        ProxyChoice("默认模型",model,enabled,active){save("defaultModel",modified("defaultModel",it))}
        ProxyChoice("默认思考强度",effort,efforts,active){save("defaultEffort",modified("defaultEffort",it))}
        ProxyChoice("运行模式",config.optString("runtime").uppercase(),listOf("POOL","ONESHOT"),active){save("runtime",modified("runtime",it.lowercase()))}
        var explain by remember{mutableStateOf(false)}
        TextButton(onClick={explain=!explain}){Text("ⓘ 运行模式与思考强度")}
        if(explain)Text("POOL 复用进程，响应更快。ONESHOT 每次独立启动，空闲占用更低。切换不打断请求，不改变模型能力或上下文。未指定强度时使用默认值，只列出已启用模型共同支持的档位。",style=MaterialTheme.typography.bodySmall)
        if(!editable)Text("模型配置不完整，当前只读。")
        for(id in catalog){
            val on=id in enabled
            val compatible=effort in capabilities(id)
            Row(verticalAlignment=Alignment.CenterVertically){
                Checkbox(on,{checked->
                    val next=if(checked)enabled+id else enabled-id
                    save("enabledModels",modified("enabledModels",JSONArray(next)))
                },enabled=active&&id!=model&&(on||compatible),modifier=Modifier.semantics{contentDescription="启用 $id"})
                Column(Modifier.weight(1f)){
                    Text(id+if(id==model)" · 服务默认" else "")
                    ProxyHealth.modelLabel(status,id).takeIf{it.isNotBlank()}?.let{Text(it,style=MaterialTheme.typography.bodySmall)}
                    Text(if(!on&&!compatible)"请先切换默认思考强度" else capabilities(id).joinToString(" · "),style=MaterialTheme.typography.bodySmall)
                }
            }
        }
    }
}

@Composable internal fun NativeProxySecret(c:Context,id:String){
    var notice by remember(id){mutableStateOf("")}
    Row(verticalAlignment=Alignment.CenterVertically){
        Text("************",Modifier.weight(1f).clearAndSetSemantics{contentDescription="已隐藏 Key"},maxLines=1)
        IconButton(onClick={notice="手机私网入口不能查看或复制密钥。请在 Big 本机或本人 Tailscale HTTPS 控制台操作。"},modifier=Modifier.semantics{contentDescription="查看 Key 访问限制"}){
            val ink=LocalContentColor.current
            Canvas(Modifier.size(24.dp,16.dp)){
                drawOval(ink,style=Stroke(2.dp.toPx()))
                drawCircle(ink,4.dp.toPx())
                drawLine(ink,Offset.Zero,Offset(size.width,size.height),2.dp.toPx())
            }
        }
        TextButton(onClick={
            notice=try{
                checkNotNull(c.getSystemService(ClipboardManager::class.java)).setPrimaryClip(ClipData.newPlainText("Key ID",id))
                "已复制公开 ID，密钥仍隐藏。"
            }catch(_:Exception){"复制 ID 失败。"}
        }){Text("复制 ID")}
    }
    if(notice.isNotEmpty())Text(notice,style=MaterialTheme.typography.bodySmall)
}



