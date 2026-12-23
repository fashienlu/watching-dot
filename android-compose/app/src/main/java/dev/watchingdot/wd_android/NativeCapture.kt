package dev.watchingdot.wd_android

import android.app.Notification
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Build
import android.util.Base64
import java.security.MessageDigest
import org.json.JSONObject

internal object NativeCapture {
    fun hash(vararg fields:String):String {
        val digest=MessageDigest.getInstance("SHA-256")
        for (s in fields) {
            val bytes=s.toByteArray()
            digest.update(bytes.size.toString().toByteArray())
            digest.update(58.toByte());digest.update(bytes)
        }
        return digest.digest().joinToString("") { "%02x".format(it.toInt() and 255) }
    }
    fun classify(n:Notification):String {
        val e=n.extras
        val style=e?.getString(Notification.EXTRA_TEMPLATE)
        val base=when {
            n.category==Notification.CATEGORY_CALL || style=="android.app.Notification\$CallStyle" -> "通话"
            n.category==Notification.CATEGORY_MESSAGE || e?.containsKey(Notification.EXTRA_MESSAGES)==true || style=="android.app.Notification\$MessagingStyle" -> "消息"
            n.category==Notification.CATEGORY_PROGRESS || (e?.getInt(Notification.EXTRA_PROGRESS_MAX)?:0)>0 ||
                e?.getBoolean(Notification.EXTRA_PROGRESS_INDETERMINATE)==true || style=="android.app.Notification\$ProgressStyle" -> "进度"
            n.category==Notification.CATEGORY_ALARM -> "闹钟"
            n.category==Notification.CATEGORY_EMAIL -> "邮件"
            n.category==Notification.CATEGORY_SERVICE -> "服务"
            n.category==Notification.CATEGORY_STATUS -> "状态"
            style=="android.app.Notification\$BigPictureStyle" -> "图片"
            style=="android.app.Notification\$BigTextStyle" || style=="android.app.Notification\$InboxStyle" -> "普通"
            n.category.isNullOrBlank() && style.isNullOrBlank() && e?.containsKey(Notification.EXTRA_TEXT)==true -> "普通"
            else -> "未知"
        }
        return when {
            Build.VERSION.SDK_INT>=36 && n.flags and Notification.FLAG_PROMOTED_ONGOING!=0 -> "实时 · "+base
            n.flags and Notification.FLAG_FOREGROUND_SERVICE!=0 -> "前台服务 · "+base
            n.flags and Notification.FLAG_ONGOING_EVENT!=0 -> "常驻 · "+base
            else -> base
        }
    }
    private val icons=android.util.LruCache<String,String>(64)
    @Suppress("DEPRECATION")
    fun icon(c:Context,app:String):Pair<Long,String>?=runCatching {
        val pm=c.packageManager
        val info=pm.getPackageInfo(app,0)
        val ver=if(Build.VERSION.SDK_INT>=28)info.longVersionCode else info.versionCode.toLong()
        val key=app+":"+ver
        val value=icons.get(key)?:run{
            val ai=info.applicationInfo?:return null
            if(ai.icon==0)return null
            val drawable=pm.getDrawable(app,ai.icon,ai)?:return null
            val image=Bitmap.createBitmap(32,32,Bitmap.Config.ARGB_8888)
            drawable.setBounds(0,0,32,32);drawable.draw(Canvas(image))
            val raw=ByteArray(4096)
            for(i in 0 until 1024){
                val p=image.getPixel(i%32,i/32)
                raw[4*i]=(p ushr 16).toByte();raw[4*i+1]=(p ushr 8).toByte()
                raw[4*i+2]=p.toByte();raw[4*i+3]=(p ushr 24).toByte()
            }
            image.recycle()
            Base64.encodeToString(raw,Base64.NO_WRAP).also{icons.put(key,it)}
        }
        ver to value
    }.getOrNull()
    fun state(previous:String?,removed:Boolean)=when{
        removed->"removed"
        previous==null||previous=="removed"->"posted"
        else->"updated"
    }
}
