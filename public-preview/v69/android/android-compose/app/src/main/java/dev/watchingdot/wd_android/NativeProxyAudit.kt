package dev.watchingdot.wd_android
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONObject

/** v33.9 metadata-only audit. No request正文/secret reveal endpoints are enabled here. */
internal fun effortAuditLabels(row:JSONObject):List<Pair<String,String>> {
    fun field(k:String)=row.optString(k).takeIf{it.isNotBlank()&&it!="null"}?.take(128)?:"未记录"
    val source=when(row.optString("effortSource")){"request"->"请求指定";"model-config"->"模型配置";"proxy-default"->"代理默认";else->"未记录"}
    return listOf("请求指定档位" to field("requestedEffort"),"代理配置默认档位" to field("configuredEffort"),
        "提交给上游的档位" to field("executionEffort"),"档位来源" to source,"旧版档位记录（含义不完整）" to field("effort"))
}
@Composable internal fun NativeProxyAudit(status:JSONObject){
    val config=status.optJSONObject("config")
    Text("运行模式：${config?.optString("runtime")?.takeIf{it.isNotBlank()}?:"未确认"}")
    val models=status.optJSONArray("supportedModels")
    val byModel=config?.optJSONObject("effortByModel")
    if(models!=null&&models.length() in 1..256){
        var expanded by remember{mutableStateOf(false)}
        TextButton(onClick={expanded=!expanded}){Text("各模型默认档位")}
        if(expanded)for(i in 0 until models.length()){
            val name=models.optString(i).take(128)
            if(name.isNotBlank())Text("$name：${byModel?.optString(name)?.takeIf{it.isNotBlank()}?:"low（默认）"}",style=MaterialTheme.typography.bodySmall)
        }
    }
    var open by remember{mutableStateOf(false)}
    TextButton(onClick={open=!open}){Text(if(open)"收起请求明细" else "请求参数与用量明细")}
    if(!open)return
    val keys=status.optJSONArray("keys")
    val names=remember(status){buildMap<String,String>{
        put("legacy","旧 Key")
        if(keys!=null)for(i in 0 until keys.length())keys.optJSONObject(i)?.let{put(it.optString("id"),it.optString("label").take(64))}
    }}
    val raw=status.optJSONArray("recent")
    if(raw==null){Text("代理未返回逐次记录");return}
    val rows=(0 until minOf(raw.length(),250)).mapNotNull{raw.optJSONObject(it)}
    var key by remember{mutableStateOf("")};var model by remember{mutableStateOf("")}
    var outcome by remember{mutableStateOf("")};var endpoint by remember{mutableStateOf("")}
    @Composable fun Selector(label:String,selected:String,values:List<Pair<String,String>>,choose:(String)->Unit){
        var visible by remember{mutableStateOf(false)}
        Box{OutlinedButton(onClick={visible=true},modifier=Modifier.fillMaxWidth()){Text(label+"："+(values.firstOrNull{it.first==selected}?.second?:"全部"))}
            DropdownMenu(visible,{visible=false}){DropdownMenuItem(text={Text("全部")},onClick={visible=false;choose("")})
                for((v,name) in values)DropdownMenuItem(text={Text(name.take(128))},onClick={visible=false;choose(v)})}}
    }
    Selector("Key",key,names.entries.map{it.key to it.value}){key=it}
    Selector("模型",model,rows.map{it.optString("model")}.filter{it.isNotBlank()}.distinct().map{it to it}){model=it}
    Selector("接口",endpoint,rows.map{it.optString("endpoint")}.filter{it.isNotBlank()}.distinct().map{it to it}){endpoint=it}
    Selector("结果",outcome,listOf("ok" to "成功","failed" to "失败","aborted" to "中断")){outcome=it}
    val filtered=rows.filter{(key.isBlank()||it.optString("keyId")==key)&&(model.isBlank()||it.optString("model")==model)&&(endpoint.isBlank()||it.optString("endpoint")==endpoint)&&(outcome.isBlank()||it.optString("outcome")==outcome)}
    Text("匹配 ${filtered.size} 条，仅显示允许的请求参数和用量；不表示上游实际采用全部参数。",style=MaterialTheme.typography.bodySmall)
    var limit by remember(key,model,endpoint,outcome){mutableIntStateOf(8)}
    for(row in filtered.take(limit)){
        var show by remember(row.optString("id")){mutableStateOf(false)}
        val name=names[row.optString("keyId")]?:"未知 Key"
        TextButton(onClick={show=!show}){Text("$name · ${row.optString("at").take(24)} · ${row.optString("outcome").take(12)}")}
        if(show){
            val safe=listOf("接口" to "endpoint","请求模型" to "requestedModel","提交给上游的模型" to "model","总耗时(ms)" to "ms","输入Token" to "inputTokens","输出Token" to "outputTokens","缓存输入Token" to "cachedTokens","推理Token" to "reasoningTokens","HTTP状态" to "http")
            for((label,k) in safe)Text("$label：${row.optString(k).takeIf{it.isNotBlank()&&it!="null"}?.take(128)?:"未记录"}",style=MaterialTheme.typography.bodySmall)
            for((label,v) in effortAuditLabels(row))Text("$label：$v",style=MaterialTheme.typography.bodySmall)
        }
    }
    if(filtered.size>limit)TextButton(onClick={limit+=8}){Text("加载更多")}
}
