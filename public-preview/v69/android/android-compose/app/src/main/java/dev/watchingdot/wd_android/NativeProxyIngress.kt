package dev.watchingdot.wd_android

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*
import org.json.JSONObject
import java.net.URL
import javax.net.ssl.HttpsURLConnection

internal object ProxyHealth {
    fun valid(code:Int,json:JSONObject)=code in 200..299 && listOf("status","gateway","proxy").all{json.opt(it)=="ok"}
    suspend fun measure(base:String,sample:()->Long={-2L}):Long = -2L
    fun modelLabel(s:JSONObject?,id:String):String {
        val hidden=s?.optJSONObject("modelCatalog")?.optJSONObject(id)?.opt("listed")==false
        val enabled=s?.optJSONObject("config")?.optJSONArray("enabledModels")
        val off=enabled!=null && (0 until enabled.length()).none{enabled.optString(it)==id}
        return listOfNotNull(if(hidden)"上游隐藏" else null,if(off)"未开启" else null).joinToString(" · ")
    }
}
@Composable internal fun NativeProxyIngress(c:Context,status:JSONObject?,service:String?,initial:Map<String,Long> = emptyMap()) {
    Text("Proxy endpoint is not configured for this public distribution. No health probe will be sent.")
}
