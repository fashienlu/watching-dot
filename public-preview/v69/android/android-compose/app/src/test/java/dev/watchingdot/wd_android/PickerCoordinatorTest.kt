package dev.watchingdot.wd_android
import org.junit.Test
import org.junit.Assert.*
import android.net.Uri
import androidx.compose.runtime.MutableState
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelProvider
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.junit.runner.RunWith
import dev.watchingdot.wd_android.PickerCoordinator.Work
import dev.watchingdot.wd_android.PickerCoordinator.Decision

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class PickerCoordinatorTest {
    @Test fun awaitingAutomaticRefreshKeepsOneAuthorizedSelection(){
        val picker=PickerCoordinator<String>()
        assertTrue(picker.begin(3,99,100,Work.AUTO))
        assertSame(Decision.Queued,picker.result("synthetic",1000,Work.AUTO))
        assertTrue(picker.outstanding)
        assertSame(Decision.Ignored,picker.result("duplicate",1001,Work.AUTO))
        assertSame(Decision.Ignored,picker.take(1100,Work.AUTO))
        val ready=picker.take(1200,Work.IDLE) as Decision.Ready
        assertEquals(3L,ready.selection.ticket.power)
        assertEquals(99L,ready.selection.ticket.seq)
        assertEquals("synthetic",ready.selection.value)
        assertFalse(picker.outstanding)
        assertSame(Decision.Ignored,picker.take(1201,Work.IDLE))
        assertSame(Decision.Ignored,picker.result("duplicate",1202,Work.IDLE))
    }
    @Test fun cancellationExpiryAndProcessDeathNeverLaunch(){
        val p=PickerCoordinator<String>()
        assertTrue(p.begin(1,null,0,Work.IDLE))
        assertSame(Decision.Cancelled,p.result(null,500,Work.IDLE))
        assertFalse(p.outstanding)
        assertTrue(p.begin(1,null,1000,Work.IDLE))
        assertSame(Decision.Expired,p.result("old",301001,Work.IDLE))
        assertFalse(p.outstanding)
        assertSame(Decision.Expired,PickerCoordinator<String>().result("recreated-without-ticket",4,Work.IDLE))
        assertFalse(p.begin(-1,null,10,Work.IDLE))
    }
    @Test fun queuedTicketExpiresWithBusyStillActive(){
        val p=PickerCoordinator<String>()
        assertTrue(p.begin(5,null,10,Work.AUTO))
        assertSame(Decision.Queued,p.result("selected",100,Work.AUTO))
        assertEquals(30001L,p.pendingDelay(100))
        assertSame(Decision.Expired,p.take(30101,Work.AUTO))
        assertFalse(p.outstanding)
        assertSame(Decision.Ignored,p.take(30102,Work.IDLE))
    }
    @Test fun originalPickerLifetimeStillAppliesToQueuedResult(){
        val p=PickerCoordinator<String>()
        assertTrue(p.begin(7,1,0,Work.IDLE))
        assertSame(Decision.Queued,p.result("near expiry",299990,Work.AUTO))
        assertEquals(11L,p.pendingDelay(299990))
        assertSame(Decision.Expired,p.take(300001,Work.IDLE))
    }
    @Test fun manualConflictIsNotQueuedAndSecondPickerCannotSupersedeFirst(){
        val p=PickerCoordinator<String>()
        assertFalse(p.begin(1,null,0,Work.USER))
        assertTrue(p.begin(2,null,1,Work.IDLE))
        assertFalse(p.begin(3,null,2,Work.IDLE))
        assertSame(Decision.Conflict,p.result("result",3,Work.USER))
        assertFalse(p.outstanding)
        assertSame(Decision.Ignored,p.take(4,Work.IDLE))
    }
    @Test fun realViewModelRetainsTicketAcrossRecreationAndQueuesActualBusyPath(){
        val app=RuntimeEnvironment.getApplication()
        val store=ViewModelStore()
        val provider1=ViewModelProvider(store,ViewModelProvider.AndroidViewModelFactory(app))
        val model=provider1[ChatModel::class.java]
        try{
            fun stateField(name:String)=model.javaClass.getDeclaredField(name+"$"+"delegate").apply{isAccessible=true}.get(model)
            @Suppress("UNCHECKED_CAST")
            (stateField("snapshot") as MutableState<Snapshot>).value=Snapshot(true,true,setOf("file:write"))
            @Suppress("UNCHECKED_CAST")
            (stateField("busy") as MutableState<Boolean>).value=true
            model.javaClass.getDeclaredField("busyAutomatic").apply{isAccessible=true}.setBoolean(model,true)
            assertTrue(model.beginPicker(null))
            val provider2=ViewModelProvider(store,ViewModelProvider.AndroidViewModelFactory(app))
            val recreated=provider2[ChatModel::class.java]
            assertSame(model,recreated)
            recreated.picked(Uri.parse("content://qa.synthetic/one"))
            assertEquals("文件已选，等待当前刷新结束",model.success)
            assertNull(model.error)
            recreated.picked(Uri.parse("content://qa.synthetic/duplicate"))
            @Suppress("UNCHECKED_CAST")
            val p=model.javaClass.getDeclaredField("picker").apply{isAccessible=true}.get(model) as PickerCoordinator<Uri>
            val ready=p.take(android.os.SystemClock.elapsedRealtime(),Work.IDLE) as Decision.Ready
            assertEquals("content://qa.synthetic/one",ready.selection.value.toString())
            assertSame(Decision.Ignored,p.take(android.os.SystemClock.elapsedRealtime(),Work.IDLE))
        }finally{store.clear()}
    }

    @Test fun poweredOffThenOnDoesNotReviveSelectedPowerTicket(){
        val app=RuntimeEnvironment.getApplication()
        val p=PickerCoordinator<String>()
        WdPower.set(app,true)
        val before=WdPower.ticket(app)
        assertTrue(p.begin(before,null,1,Work.AUTO))
        assertSame(Decision.Queued,p.result("synthetic",2,Work.AUTO))
        WdPower.set(app,false)
        WdPower.set(app,true)
        val selected=(p.take(3,Work.IDLE) as Decision.Ready).selection
        assertThrows(WdPower.Disabled::class.java){WdPower.requireCurrent(app,selected.ticket.power)}
        WdPower.requireCurrent(app,WdPower.ticket(app))
    }
    @Test fun actualViewModelRejectsPickerWithoutFileScope(){
        val model=ChatModel(RuntimeEnvironment.getApplication())
        assertFalse(model.beginPicker(null))
        assertEquals("当前配对没有此项权限。",model.error)
    }
}
