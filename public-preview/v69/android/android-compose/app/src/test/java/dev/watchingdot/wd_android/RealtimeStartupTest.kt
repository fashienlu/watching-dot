package dev.watchingdot.wd_android

import android.app.NotificationManager
import android.content.Intent
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class RealtimeStartupTest {
    @Test fun restorePromotesBeforeRecheckAndCannotOptIn() {
        val controller=Robolectric.buildService(WdMessagingService::class.java).create()
        val service=controller.get()
        try {
            WdRealtimeChoice.clearImmediately(service)
            service.onStartCommand(Intent().setAction("package-replaced"),0,1)
            val shadow=shadowOf(service)
            check(shadow.lastForegroundNotificationId==19632)
            check(shadow.lastForegroundNotification.channelId==WdRealtimeChoice.CHANNEL)
            check(!WdRealtimeChoice.requested(service))
            check(!WdMessagingService.running)
        } finally {controller.destroy()}
    }
    @Test fun missingTokenCannotStartAndStopClearsPreference() {
        val controller=Robolectric.buildService(WdMessagingService::class.java).create()
        val service=controller.get()
        try {
            service.onStartCommand(Intent().setAction("manual"),0,1)
            check(shadowOf(service).lastForegroundNotificationId==19632)
            check(!WdMessagingService.running && !WdRealtimeChoice.requested(service))
            WdRealtimeChoice.saveRequested(service,true)
            service.onStartCommand(Intent().setAction("stop"),0,2)
            check(!WdRealtimeChoice.requested(service))
        } finally {controller.destroy()}
    }
}

