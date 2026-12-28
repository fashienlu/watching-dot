package dev.watchingdot.wd_android

import android.app.NotificationManager
import android.content.Context
import android.os.Build
import org.json.JSONObject

/** Separate the owner's durable opt-in from the ephemeral service process state. */
internal object WdRealtimeChoice {
    const val CHANNEL = "wd.remote.messages"
    private const val PREFS = "wd-realtime-choice"
    private const val REQUESTED = "requested"
    private const val ISSUE = "last-start-issue"
    private fun prefs(c: Context) = c.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun clearImmediately(c: Context) {
        prefs(c).edit().putBoolean(REQUESTED,false).remove(ISSUE).apply()
    }
    fun requested(c: Context): Boolean = prefs(c).getBoolean(REQUESTED, false)
    fun issue(c: Context): String = prefs(c).getString(ISSUE, "").orEmpty()
    fun recordIssue(c: Context, message: String) {
        prefs(c).edit().putString(ISSUE, message).commit()
    }
    fun saveRequested(c: Context, value: Boolean, message: String = "") {
        check(prefs(c).edit().putBoolean(REQUESTED, value).putString(ISSUE, message).commit())
    }

    enum class Gate(val eligible:Boolean?,val reason:String){
        READY(true,"已满足开启实时同步条件"),
        PAUSED(false,"WD 总开关已关闭"),
        LISTENER(false,"尚未授权读取系统通知"),
        OWNER(false,"通知监听未完成旧版交接"),
        NOTIFICATIONS(false,"WD 系统通知显示权限已关闭"),
        CHANNEL_BLOCKED(false,"跨设备消息同步通知渠道已关闭"),
        UNPAIRED(false,"尚未与 Big 配对"),
        NO_READ_SCOPE(false,"当前 Big 配对没有读取消息权限"),
        PAIR_READ_FAILED(null,"本地加密配对状态无法读取；原记录保留，请重试"),
        UNKNOWN(null,"暂时无法读取本机授权或配对状态，请重试")
    }
    /** Read-only checks, independent of the chat history Snapshot. Unknown is not revocation. */
    fun gate(c:Context):Gate = try{
        if(!WdPower.enabled(c))Gate.PAUSED
        else {
            val granted=WdNotificationAccess.grantStatus(c)
            val owner=WdNotificationAccess.ownerEligibility(c.packageName,granted,WdNotificationAccess.enabledListeners(c),true)
            if(owner==null)Gate.UNKNOWN
            else if(owner==false)if(granted==false)Gate.LISTENER else Gate.OWNER
            else {
                val nm=c.getSystemService(NotificationManager::class.java)
                if(nm==null)Gate.UNKNOWN
                else if(!nm.areNotificationsEnabled())Gate.NOTIFICATIONS
                else if(Build.VERSION.SDK_INT>=26 && nm.getNotificationChannel(CHANNEL)?.importance==NotificationManager.IMPORTANCE_NONE)Gate.CHANNEL_BLOCKED
                else {
                    val settings=try{JSONObject(WdClient.settings(c))}catch(_:Exception){null}
                    if(settings==null)Gate.PAIR_READ_FAILED else {
                        val scopes=settings.getJSONArray("scopes")
                        if(!settings.getBoolean("paired"))Gate.UNPAIRED
                        else if((0 until scopes.length()).none{scopes.getString(it)=="events:read"})Gate.NO_READ_SCOPE
                        else Gate.READY
                    }
                }
            }
        }
    }catch(_:Exception){Gate.UNKNOWN}
    fun eligibility(c:Context):Boolean?=gate(c).eligible

    /** A user click may request a check even if cached chat state is unavailable.
        START never runs for a known denial or unknown state. */
    internal fun canStart(gate:Gate)=gate==Gate.READY
}

