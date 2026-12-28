package dev.watchingdot.wd_android

import android.app.NotificationManager
import android.content.ComponentName
import android.content.Context
import android.os.SystemClock
import android.provider.Settings
import android.service.notification.NotificationListenerService
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong

internal object WdNotificationAccess {
    private val connected = AtomicBoolean(false)
    private val lastRebind = AtomicLong(-60_000)
    private const val componentClass = "dev.watchingdot.wd_android.WdNotificationListener"

    private fun component(c: Context) = ComponentName(c.packageName, componentClass)
    fun enabledListeners(c: Context): String? =
        runCatching { Settings.Secure.getString(c.contentResolver, "enabled_notification_listeners") }.getOrNull()

    fun grantStatus(c: Context): Boolean? = runCatching {
        if (android.os.Build.VERSION.SDK_INT < 27) return@runCatching androidx.core.app.NotificationManagerCompat.getEnabledListenerPackages(c).contains(c.packageName)
        c.getSystemService(NotificationManager::class.java)?.isNotificationListenerAccessGranted(component(c))
    }.getOrNull()
    fun grant(c: Context): Boolean = grantStatus(c)==true
    internal fun ownerEligibility(host:String,granted:Boolean?,enabled:String?,powered:Boolean):Boolean? {
        if(!powered)return false
        if(host==WdNotificationOwner.LEGACY)return true
        if(granted==false)return false
        if(granted==null||enabled==null)return null
        return WdNotificationOwner.mayDeliver(host,enabled,true)
    }
    fun deliveryEligibility(c:Context):Boolean? =
        ownerEligibility(c.packageName,grantStatus(c),enabledListeners(c),WdPower.enabled(c))

    fun mayDeliver(c: Context): Boolean {
        if (!WdPower.enabled(c)) return false
        if (c.packageName == WdNotificationOwner.LEGACY) return true
        return grant(c) && WdNotificationOwner.mayDeliver(c.packageName, enabledListeners(c), true)
    }

    fun setConnected(value: Boolean) { connected.set(value) }

    fun state(c: Context): String {
        if (!WdPower.enabled(c)) return "paused"
        if (!grant(c)) return "permission-required"
        if (!mayDeliver(c)) return "handover-required"
        if (connected.get()) return "listener-ready"
        if (c.packageName == WdNotificationOwner.REACT) {
            val now = SystemClock.elapsedRealtime()
            val previous = lastRebind.get()
            if (now - previous >= 45_000 && lastRebind.compareAndSet(previous, now)) {
                runCatching { NotificationListenerService.requestRebind(component(c)) }
            }
        }
        return "waiting-for-listener"
    }
}
