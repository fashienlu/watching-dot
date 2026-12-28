package dev.watchingdot.wd_android

import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

internal data class ProxyPublicReceipt(val verifiedAtUnixMs:Long)
internal data class ProxyIngress(val label:String,val base:String,val ollama:Boolean,val hint:String){
    val openAiBase get()=base+"/v1"
    val protocols get()=if(ollama)"Responses / Chat Completions（兼容转换） / Ollama（兼容转换）" else "Responses / Chat Completions（兼容转换）"
    fun routeLabel(url:String)=when {
        url.endsWith("/v1/responses")->"Responses"
        url.endsWith("/v1/chat/completions")->"Chat Completions（兼容转换）"
        url.endsWith("/api/chat")->"Ollama Chat（兼容转换）"
        url.endsWith("/api/generate")->"Ollama Generate（兼容转换）"
        url.endsWith("/v1/models")->"模型列表"
        url.endsWith("/v1/key-info")->"Key 信息"
        url.endsWith("/v1/quota")->"额度"
        url.endsWith("/v1/pricing")->"计价"
        url.endsWith("/api/tags")->"Ollama 模型目录"
        else->"Ollama 模型详情"
    }
    fun routes():List<Pair<String,String>> = buildList{
        add("POST" to "$base/v1/responses");add("GET" to "$base/v1/models");add("POST" to "$base/v1/chat/completions")
        if(ollama){add("POST" to "$base/api/chat");add("POST" to "$base/api/generate");add("GET" to "$base/api/tags");add("POST" to "$base/api/show")}
    }
}
internal object ProxyIngressPolicy{
    fun parse(status:JSONObject?,now:Long=System.currentTimeMillis()):ProxyPublicReceipt?=null
    fun list(receipt:ProxyPublicReceipt?):List<ProxyIngress> = emptyList()
    fun models(status:JSONObject?):List<String>{
        val a=status?.optJSONArray("supportedModels")?:return emptyList()
        val valid=Regex("^[A-Za-z0-9][A-Za-z0-9_.:/-]{0,127}$")
        return (0 until minOf(a.length(),4096)).mapNotNull{a.opt(it) as? String}.filter(valid::matches).distinct().take(256)
    }
}
