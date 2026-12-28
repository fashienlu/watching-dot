package dev.watchingdot.wd_android

import android.content.Intent
import android.os.Parcel
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class ParcelStartTest {
    private fun roundTrip(source:Intent):Intent {
        val a=Parcel.obtain()
        val b=Parcel.obtain()
        try {
            source.writeToParcel(a,0)
            val bytes=a.marshall()
            b.unmarshall(bytes,0,bytes.size)
            b.setDataPosition(0)
            return Intent.CREATOR.createFromParcel(b)
        }finally{a.recycle();b.recycle()}
    }
    @Test fun twoManualStarts(){
        repeat(3){i->
            val ctl=Robolectric.buildService(WdMessagingService::class.java).create()
            val s=ctl.get()
            try {
                WdRealtimeChoice.clearImmediately(s)
                WdMessagingService.start(s,WdRealtimeChoice.Gate.READY)
                val intent=checkNotNull(shadowOf(s.application).nextStartedService)
                val copy=roundTrip(intent)
                val stored=checkNotNull(intent.getStringExtra("manual-token"))
                val decoded=copy.getStringExtra("manual-token")
                check(stored==decoded && stored!==decoded)
                s.onStartCommand(if(i==2)intent else copy,0,1)
                val promoted=shadowOf(s).lastForegroundNotificationId==19632
                println("attempt=$i equal=true originalControl=${i==2} promoted=$promoted")
                check(promoted)
                val first=checkNotNull(worker(s))
                s.onStartCommand(copy,0,2)
                check(worker(s)===first)
                kotlinx.coroutines.runBlocking { kotlinx.coroutines.withTimeout(4000){first.join()} }
                check(!WdRealtimeChoice.requested(s))
                check(!WdMessagingService.running)
            }finally{
                s.onStartCommand(Intent("stop"),0,2)
                ctl.destroy()
            }
        }
    }
    private fun worker(s:WdMessagingService)=WdMessagingService::class.java.getDeclaredField("job").apply{isAccessible=true}.get(s) as? kotlinx.coroutines.Job

    @Test fun invalidAndLostProcessStateCannotSync(){
        for(intent in listOf(null,Intent("unknown"),Intent("manual").putExtra("manual-token","stale"),Intent("manual").putExtra("manual-token",42),Intent("stop"))){
            val ctl=Robolectric.buildService(WdMessagingService::class.java).create()
            val s=ctl.get()
            try{
                WdRealtimeChoice.clearImmediately(s)
                check(s.onStartCommand(intent,0,1)==android.app.Service.START_NOT_STICKY)
                check(shadowOf(s).lastForegroundNotificationId==19632)
                check(shadowOf(s).isStoppedBySelf)
                check(worker(s)==null && !WdMessagingService.running && !WdRealtimeChoice.requested(s))
            }finally{ctl.destroy()}
        }
    }

    @Test fun staleCannotConsumeNewOrSurviveStop(){
        val ctl=Robolectric.buildService(WdMessagingService::class.java).create()
        val s=ctl.get()
        try{
            val app=shadowOf(s.application)
            WdMessagingService.start(s,WdRealtimeChoice.Gate.READY)
            val stale=roundTrip(checkNotNull(app.nextStartedService))
            WdMessagingService.stop(s)
            WdMessagingService.start(s,WdRealtimeChoice.Gate.READY)
            val fresh=roundTrip(checkNotNull(app.nextStartedService))
            s.onStartCommand(stale,0,1)
            check(worker(s)==null)
            s.onStartCommand(fresh,0,2)
            check(worker(s)!=null)
            s.onStartCommand(Intent("stop"),0,3)
            check(!WdRealtimeChoice.requested(s))
        }finally{ctl.destroy()}
    }

    @Test fun actualGateDeniedBeforeAnyRequest(){
        val app=org.robolectric.RuntimeEnvironment.getApplication()
        check(WdRealtimeChoice.gate(app)!=WdRealtimeChoice.Gate.READY)
        for(g in WdRealtimeChoice.Gate.values()){
            if(g==WdRealtimeChoice.Gate.READY)continue
            check(runCatching{WdMessagingService.start(app,g)}.isFailure)
            check(shadowOf(app).nextStartedService==null)
        }
    }
}
