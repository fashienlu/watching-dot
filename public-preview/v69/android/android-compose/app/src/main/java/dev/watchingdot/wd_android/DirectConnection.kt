package dev.watchingdot.wd_android

import androidx.compose.runtime.staticCompositionLocalOf
import org.json.JSONObject
import javax.net.ssl.SSLSocket

internal interface DirectConnection {
    suspend fun nextIncoming():IncomingDocument?
    val clientPin:String
    val serverPin:String
    suspend fun <T> transfer(intent:JSONObject,body:(SSLSocket,()->Unit)->T):T
}
internal val LocalDirectConnection=staticCompositionLocalOf<DirectConnection?>{null}

internal suspend fun DirectConnection.uploadDocument(file:DirectUpload):Long {
    val intent=JSONObject().put("upload",true).put("entries",file.count).put("bytes",file.size)
        .put("certificate",clientPin).put("manifest",file.manifest)
    return transfer(intent){socket,guard->
        file.send(socket,serverPin,clientPin){manifest,peer->
            guard()
            manifest==file.manifest && peer==serverPin
        }
    }
}
