package dev.watchingdot.wd_android

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** OS-delivered self-update only. No boot, no periodic wakeup, and no inferred opt-in. */
class WdPackageReplacedReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        val pending=goAsync()
        Thread {
            try { WdMessagingService.recoverAfterPackageReplacement(context.applicationContext) }
            finally { pending.finish() }
        }.start()
    }
}

