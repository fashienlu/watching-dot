package dev.watchingdot.wd_android

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class WdConsolePolicyTest {
    private fun status(st:String,controls:Boolean=true)=JSONObject("""{"at":100000,"services":[{"id":"receiver","name":"Flip2","status":"$st"}],"controls":${if(controls)"[\"receiver\"]" else "[]"}}""")
    @Test fun trustedRoutesOnly(){
        assertTrue(WdConsolePolicy.allowed("GET","/api/status"))
        assertTrue(WdConsolePolicy.allowed("GET","/api/resources/history?metric=cpu&minutes=60"))
        assertTrue(WdConsolePolicy.allowed("GET","/api/resources/history?metric=cpu&minutes=15"))
        assertFalse(WdConsolePolicy.allowed("GET","/api/resources/history?metric=cpu&minutes=360"))
        assertFalse(WdConsolePolicy.allowed("GET","/api/resources/history?metric=cpu&minutes=1440"))
        assertTrue(WdConsolePolicy.allowed("POST","/api/services/receiver/action"))
        assertFalse(WdConsolePolicy.allowed("POST","/api/codex-proxy/admin/reveal"))
        assertFalse(WdConsolePolicy.allowed("GET","https://example.com/api/status"))
        assertFalse(WdConsolePolicy.allowed("GET","/api/status/../secret"))
        assertFalse(WdConsolePolicy.allowed("GET","/api/resources/history?metric=secret&minutes=60"))
        assertFalse(WdConsolePolicy.allowed("GET","/api/wd/v1/admin/protected-audit"))
    }
    @Test fun statusAndControlsGate(){
        assertTrue(WdConsolePolicy.actionAllowed(status("healthy"),"receiver","stop",110000))
        assertTrue(WdConsolePolicy.actionAllowed(status("healthy"),"receiver","restart",110000))
        assertFalse(WdConsolePolicy.actionAllowed(status("healthy"),"receiver","start",110000))
        assertTrue(WdConsolePolicy.actionAllowed(status("stopped"),"receiver","start",110000))
        assertFalse(WdConsolePolicy.actionAllowed(status("stopped"),"receiver","stop",110000))
        assertFalse(WdConsolePolicy.actionAllowed(status("error"),"receiver","start",110000))
        assertFalse(WdConsolePolicy.actionAllowed(status("healthy",false),"receiver","stop",110000))
        assertFalse(WdConsolePolicy.actionAllowed(status("healthy"),"receiver","stop",120001))
    }
    @Test fun nativeGate(){
        val r=JSONObject("""{"enabled":true,"online":true,"capture":"recording","pending":null}""")
        assertTrue(WdConsolePolicy.mediaAllowed("stop",r,true))
        assertFalse(WdConsolePolicy.mediaAllowed("start",r,true))
        r.put("pending","command")
        assertFalse(WdConsolePolicy.mediaAllowed("stop",r,true))
    }
    @Test fun fileAndProtectedRouteBoundaries(){
        val good=WdConsolePolicy.deviceList("flip","Download",listOf("abc","目录"))
        assertTrue(WdConsolePolicy.allowed("GET",good))
        assertFalse(WdConsolePolicy.safeSegment(".."))
        assertFalse(WdConsolePolicy.fileRoute("/api/device-files/flip/download?root=Download&path=%2E%2E&name=x",false))
        assertTrue(WdConsolePolicy.fileRoute("/api/device-files/flip/upload?root=Download&path=abc&name=test&overwrite=0",true))
        assertFalse(WdConsolePolicy.fileRoute("/api/device-files/flip/upload?root=Download&path=abc&name=test&overwrite=1",true))
        assertFalse(WdConsolePolicy.allowed("POST","/api/codex-proxy/admin/create-key"))
        assertFalse(WdConsolePolicy.allowed("POST","/api/codex-proxy/admin/reveal-key"))
        assertFalse(WdConsolePolicy.allowed("POST","/api/codex-proxy/admin/request-content-detail"))
    }
    private fun receipt(id:String,state:String,startedAt:Long=100000,at:Long=100000)=JSONObject().put("id",id).put("action","start").put("state",state).put("startedAt",startedAt).put("at",at)
    private fun parallel(vararg ops:JSONObject)=JSONObject("""{"at":100010,"services":[{"id":"obs-desktop","status":"stopped"},{"id":"receiver","status":"stopped"},{"id":"codex-proxy","status":"stopped"},{"id":"obs-notifier","status":"stopped"}],"controls":["obs-desktop","obs-notifier","receiver","codex-proxy"]}""").put("operations",org.json.JSONArray(ops.toList()))
    @Test fun operationsAreIndependentButSharedResourceIsLocked(){
        val active=parallel(receipt("obs-desktop","working"),receipt("receiver","working"))
        assertTrue(WdConsolePolicy.serviceBlocked(active,"obs-desktop"));assertTrue(WdConsolePolicy.serviceBlocked(active,"obs-notifier"));assertTrue(WdConsolePolicy.serviceBlocked(active,"receiver"));assertFalse(WdConsolePolicy.serviceBlocked(active,"codex-proxy"))
        assertTrue(WdConsolePolicy.actionAllowed(active,"codex-proxy","start",100010));assertFalse(WdConsolePolicy.actionAllowed(active,"obs-desktop","start",100010))
        val failure=parallel(receipt("obs-desktop","error"),receipt("receiver","working"));assertFalse(WdConsolePolicy.serviceBlocked(failure,"obs-notifier"));assertTrue(WdConsolePolicy.serviceBlocked(failure,"receiver"))
    }
    @Test fun malformedOperationsFailClosedAndDoNotWaitForWrongReceipt(){
        val malformed=parallel(receipt("receiver","working"),receipt("receiver","done"));assertTrue(WdConsolePolicy.serviceBlocked(malformed,"codex-proxy"));assertEquals(WdConsolePolicy.ReceiptKind.MISMATCH,WdConsolePolicy.receiptOutcome(malformed,"obs-desktop","start",100000).kind)
        val newer=parallel(receipt("obs-desktop","working",100001,100001));assertEquals(WdConsolePolicy.ReceiptKind.MISMATCH,WdConsolePolicy.receiptOutcome(newer,"obs-desktop","start",100000).kind)
        val older=parallel(receipt("obs-desktop","done",99999,99999));assertEquals(WdConsolePolicy.ReceiptKind.PENDING,WdConsolePolicy.receiptOutcome(older,"obs-desktop","start",100000).kind)
        val other=parallel(receipt("receiver","working"));assertEquals(WdConsolePolicy.ReceiptKind.PENDING,WdConsolePolicy.receiptOutcome(other,"obs-desktop","start",100000).kind)
    }
    @Test fun actualSnapshotMustConfirmReceipt(){
        val done=parallel(receipt("obs-desktop","done",100000,100001));assertEquals(WdConsolePolicy.ReceiptKind.PENDING,WdConsolePolicy.receiptOutcome(done,"obs-desktop","start",100000).kind)
        done.getJSONArray("services").getJSONObject(0).put("status","running");assertEquals(WdConsolePolicy.ReceiptKind.DONE,WdConsolePolicy.receiptOutcome(done,"obs-desktop","start",100000).kind)
        done.put("at",100000);assertEquals(WdConsolePolicy.ReceiptKind.PENDING,WdConsolePolicy.receiptOutcome(done,"obs-desktop","start",100000).kind)
    }
}
