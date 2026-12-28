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
    fun appLabel(c:Context,app:String,n:Notification?=null):String? {
        val pm=c.packageManager
        fun clean(v:CharSequence?)=v?.toString()?.filterNot{it.isISOControl()}?.trim()?.take(128)?.takeIf{it.isNotBlank()&&it!=app}
        runCatching { clean(pm.getApplicationLabel(pm.getApplicationInfo(app,0))) }.getOrNull()?.let{return it}
        @Suppress("DEPRECATION")
        val info=runCatching { n?.extras?.getParcelable<android.content.pm.ApplicationInfo>("android.appInfo") }.getOrNull()
        if(info==null||info.packageName!=app)return null
        return runCatching{clean(pm.getApplicationLabel(info))}.getOrNull()?:clean(info.nonLocalizedLabel)
    }
    private val icons=android.util.LruCache<String,String>(64)
    private fun rgba(drawable:android.graphics.drawable.Drawable):ByteArray {
        val image=Bitmap.createBitmap(32,32,Bitmap.Config.ARGB_8888)
        try {
            drawable.setBounds(0,0,32,32);drawable.draw(Canvas(image))
            val raw=ByteArray(4096)
            var visible=false
            for(i in 0 until 1024){
                val p=image.getPixel(i%32,i/32);val a=(p ushr 24) and 255
                raw[4*i]=(p ushr 16).toByte();raw[4*i+1]=(p ushr 8).toByte();raw[4*i+2]=p.toByte();raw[4*i+3]=a.toByte()
                if(a>0)visible=true
            }
            require(visible){"empty icon"}
            return raw
        }finally{image.recycle()}
    }
    // Keep the fallback cache namespace within the exact JavaScript integer range.
    internal fun fallbackVersion(raw:ByteArray):Long {
        val hash=MessageDigest.getInstance("SHA-256").digest(raw)
        var v=0L;for(i in 0 until 6)v=(v shl 8) or (hash[i].toLong() and 255L)
        return (1L shl 52) or v
    }
    @Suppress("DEPRECATION")
    fun icon(c:Context,app:String,source:Notification?=null):Pair<Long,String>? {
        val launcher=runCatching {
            val pm=c.packageManager;val info=pm.getPackageInfo(app,0)
            val ver=if(Build.VERSION.SDK_INT>=28)info.longVersionCode else info.versionCode.toLong()
            val key=app+":"+ver
            val data=icons.get(key)?:run{
                val ai=checkNotNull(info.applicationInfo);require(ai.icon!=0)
                val drawable=checkNotNull(pm.getDrawable(app,ai.icon,ai))
                Base64.encodeToString(rgba(drawable),Base64.NO_WRAP).also{icons.put(key,it)}
            }
            ver to data
        }.getOrNull()
        if(launcher!=null)return launcher
        // Package visibility can prevent launcher lookup. Android already provided this
        // notification's source smallIcon to the authorized listener. Never use largeIcon.
        return runCatching {
            val drawable=checkNotNull(source?.smallIcon?.loadDrawable(c))
            val raw=rgba(drawable);val ver=fallbackVersion(raw)
            val key=app+":"+ver
            val data=icons.get(key)?:Base64.encodeToString(raw,Base64.NO_WRAP).also{icons.put(key,it)}
            ver to data
        }.getOrNull()
    }
    fun state(previous:String?,removed:Boolean)=when{
        removed->"removed"
        previous==null||previous=="removed"->"posted"
        else->"updated"
    }
}
