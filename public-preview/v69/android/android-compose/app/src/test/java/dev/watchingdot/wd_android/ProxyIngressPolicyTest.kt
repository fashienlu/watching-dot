package dev.watchingdot.wd_android
import org.json.JSONObject
import org.json.JSONArray
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class ProxyIngressPolicyTest {
 @Test fun unconfiguredOrAdvertisedOriginNeverOffersProxyRoutes(){
   val status=JSONObject().put("publicIngress",JSONObject().put("configured",true).put("url","https://example.invalid/codex/v1").put("isRealtime",false).put("verifiedAtUnixMs",System.currentTimeMillis()))
   assertNull(ProxyIngressPolicy.parse(status));assertTrue(ProxyIngressPolicy.list(null).isEmpty())
 }
 @Test fun modelIdsOnlyFromAdvertised(){
   assertEquals(listOf("gpt-6.3-astra","quant/test:q4"),ProxyIngressPolicy.models(JSONObject().put("supportedModels",JSONArray(listOf("gpt-6.3-astra","quant/test:q4",7,"malicious\nnewline"," gpt","gpt-6.3-astra")))))
 }
}
