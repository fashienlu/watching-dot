package dev.watchingdot.wd_android
import android.app.Notification
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

class WdNotificationListener:NotificationListenerService(){
    private val executor=ThreadPoolExecutor(1,1,20,TimeUnit.SECONDS,ArrayBlockingQueue(128))
    private fun ownerAllows(source: String): Boolean {
        return WdNotificationAccess.mayDeliver(applicationContext) && WdNotificationOwner.mayInspect(packageName,source,WdPower.enabled(applicationContext),WdNotificationAccess.enabledListeners(applicationContext))
    }
    override fun onListenerConnected() {
        super.onListenerConnected()
        WdNotificationAccess.setConnected(true)
        runCatching { executor.execute { runCatching { WdClient.schedule(applicationContext) } } }
    }
    override fun onListenerDisconnected() {
        WdNotificationAccess.setConnected(false)
        // A disconnect alone is not revocation; reconcile checks actual system grants.
        runCatching { executor.execute { runCatching { WdMessagingService.reconcile(applicationContext) } } }
        super.onListenerDisconnected()
    }
    override fun onNotificationPosted(sbn:StatusBarNotification)=capture(sbn,false)
    override fun onNotificationRemoved(sbn:StatusBarNotification)=capture(sbn,true)
    private fun capture(sbn:StatusBarNotification,removed:Boolean) {
        if(!ownerAllows(sbn.packageName))return
        val ticket=WdPower.ticket(applicationContext)
        try {
          executor.execute {
            try {
              if(!ownerAllows(sbn.packageName))return@execute
              WdPower.during(applicationContext,ticket) {
                val extras=sbn.notification?.extras
                val title=extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString()?.take(1024).orEmpty()
                val text=(extras?.getCharSequence(Notification.EXTRA_BIG_TEXT)?:extras?.getCharSequence(Notification.EXTRA_TEXT))?.toString()?.take(16384).orEmpty()
                WdClient.notify(applicationContext,sbn.packageName,title,text,sbn.postTime,NativeCapture.classify(sbn.notification),sbn.key,removed,sbn.notification)
              }
            } catch(_:WdPower.Disabled) { return@execute } catch(_:Exception) { fail() } catch(_:LinkageError) { fail() }
          }
        }catch(_:java.util.concurrent.RejectedExecutionException){fail()}
    }
    private fun fail(){getSharedPreferences("wd-secure",MODE_PRIVATE).edit().putBoolean("overflow",true).apply()}
    override fun onDestroy(){WdNotificationAccess.setConnected(false);executor.shutdown();super.onDestroy()}
}

