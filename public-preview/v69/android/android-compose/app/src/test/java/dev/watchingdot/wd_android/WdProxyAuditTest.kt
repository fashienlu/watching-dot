package dev.watchingdot.wd_android
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class WdProxyAuditTest {
 @Test fun v339EffortFieldsDoNotConflateAndDoNotExposeBody(){
  val x=JSONObject().put("requestedEffort","high").put("configuredEffort","low").put("executionEffort","medium").put("effortSource","request").put("body","private")
  val labels=effortAuditLabels(x).toMap()
  assertEquals("high",labels["请求指定档位"]);assertEquals("low",labels["代理配置默认档位"]);assertEquals("medium",labels["提交给上游的档位"])
  assertEquals("请求指定",labels["档位来源"]);assertFalse(labels.values.contains("private"))
 }
}
