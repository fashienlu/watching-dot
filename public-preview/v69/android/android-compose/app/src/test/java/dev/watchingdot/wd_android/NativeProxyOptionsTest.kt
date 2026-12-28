package dev.watchingdot.wd_android

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class NativeProxyOptionsTest {
    @Test fun commonEffortsAndRevision(){
        val state=JSONObject("""{"config":{"defaultModel":"a","enabledModels":["a","b"],"revision":4,"runtime":"pool","effortByModel":{"a":"medium"}},"availableModels":["a","b","c"],"efforts":["low","medium","high"],"modelCapabilities":{"a":["medium","high"],"b":["low","medium"]}}""")
        val options=NativeProxyOptions(state)
        assertTrue(options.editable)
        assertEquals("medium",options.effort)
        assertEquals(listOf("medium"),options.efforts)
        val next=options.modified("runtime","oneshot")
        assertEquals(4,next.getInt("revision"))
        assertEquals("pool",options.config.getString("runtime"))
        assertEquals("oneshot",next.getString("runtime"))
        state.remove("availableModels")
        assertFalse(NativeProxyOptions(state).editable)
    }
    @Test fun routeBoundaries(){
        for(action in listOf("config","statistics")){
            val path="/api/codex-proxy/admin/$action"
            assertTrue(WdConsolePolicy.allowed("POST",path))
            assertFalse(WdConsolePolicy.allowed("GET",path))
            assertFalse(WdConsolePolicy.allowed("POST","$path/"))
        }
        assertEquals(listOf("cpu","memMiB","gpu","vramMiB"),WdConsolePolicy.metrics)
        assertFalse(WdConsolePolicy.allowed("GET","/api/resources/history?metric=diskReadKiBps&minutes=60"))
    }
}

