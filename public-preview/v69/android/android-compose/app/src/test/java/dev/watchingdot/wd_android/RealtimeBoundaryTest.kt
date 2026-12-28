package dev.watchingdot.wd_android

import android.app.Notification
import android.app.Service
import android.content.Intent
import android.service.notification.StatusBarNotification
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.*
import org.robolectric.shadows.ShadowService

@Implements(Service::class)
class DeniedPromotion:ShadowService(){
    @Implementation override fun startForeground(id:Int,notification:Notification){
        throw SecurityException("synthetic rejection")
    }
}

@Implements(StatusBarNotification::class)
class ReadProbe{
    companion object { val reads=java.util.concurrent.atomic.AtomicInteger() }
    @Implementation fun getNotification():Notification {
        reads.incrementAndGet()
        return Notification()
    }
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class RealtimeBoundaryTest{
    @Test @Config(shadows=[DeniedPromotion::class])
    fun rejectedPromotionStopsAndReleasesRequest(){
        val ctl=Robolectric.buildService(WdMessagingService::class.java).create()
        val s=ctl.get()
        try{
            WdRealtimeChoice.clearImmediately(s)
            repeat(2){
                WdMessagingService.start(s,WdRealtimeChoice.Gate.READY)
                val request=checkNotNull(shadowOf(s.application).nextStartedService)
                s.onStartCommand(request,0,it+1)
                check(shadowOf(s).isStoppedBySelf)
                check(!WdMessagingService.running && !WdRealtimeChoice.requested(s))
                check(WdMessagingService.state.value.contains("系统未允许"))
            }
        }finally{ctl.destroy()}
    }
    @Test @Config(shadows=[ReadProbe::class])
    fun noNotificationObjectReadWithoutPermission(){
        val ctl=Robolectric.buildService(WdNotificationListener::class.java).create()
        val s=ctl.get()
        try{
            check(!WdNotificationAccess.grant(s))
            val n=StatusBarNotification("qa.app","qa.app",1,"synthetic",12345,10,0,Notification(),android.os.Process.myUserHandle(),100L)
            n.notification
            check(ReadProbe.reads.get()>0)
            ReadProbe.reads.set(0)
            s.onNotificationPosted(n)
            s.onNotificationRemoved(n)
            val pool=WdNotificationListener::class.java.getDeclaredField("executor").apply{isAccessible=true}.get(s) as java.util.concurrent.ThreadPoolExecutor
            check(pool.taskCount==0L && ReadProbe.reads.get()==0)
        }finally{ctl.destroy()}
    }
}

