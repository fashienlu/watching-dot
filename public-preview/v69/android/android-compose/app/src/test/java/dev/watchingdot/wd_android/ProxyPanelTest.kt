package dev.watchingdot.wd_android

import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Looper
import android.view.View
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.material3.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import java.util.concurrent.TimeUnit
import org.json.JSONObject
import kotlinx.coroutines.runBlocking

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34],qualifiers="zh-rCN-w390dp-h844dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ProxyPanelTest {
    private fun fixture()=JSONObject("""{"publicIngress":{"configured":true,"url":"https://example.invalid/codex/v1","isRealtime":false,"verifiedAtUnixMs":${System.currentTimeMillis()}},"supportedModels":["demo-small","demo-large"],"availableModels":["demo-small","demo-large","demo-hidden"],"config":{"defaultModel":"demo-large","enabledModels":["demo-small","demo-large"]},"modelCatalog":{"demo-hidden":{"listed":false}}}""")
    @Test fun checks()=runBlocking {
        var attempted=false
        check(ProxyHealth.measure("https://example.invalid"){attempted=true;1}==-2L)
        check(!attempted)
        val ok=JSONObject("""{"status":"ok","gateway":"ok","proxy":"ok"}""")
        check(ProxyHealth.valid(200,ok)&&!ProxyHealth.valid(403,ok))
        check(!ProxyHealth.valid(200,ok.put("proxy","down")))
        val data=fixture()
        check(ProxyHealth.modelLabel(data,"demo-hidden")=="上游隐藏 · 未开启")
        check(ProxyIngressPolicy.models(data).first()!=data.getJSONObject("config").getString("defaultModel"))
    }
    @Test fun dark()=render(true,780,3200)
    @Test @Config(qualifiers="zh-rCN-w740dp-h900dp-xhdpi") fun wide()=render(false,1480,3000)
    @Test @Config(qualifiers="zh-rCN-w320dp-h680dp-xhdpi") fun narrow()=render(false,640,3400)
    private fun render(dark:Boolean,width:Int,height:Int){
        val controller=Robolectric.buildActivity(ComponentActivity::class.java).setup()
        val activity=controller.get()
        val data=fixture()
        val original=data.toString()
        activity.setContent {
            MaterialTheme(colorScheme=if(dark)night else lightColorScheme()){
                Surface{ Column(androidx.compose.ui.Modifier.verticalScroll(rememberScrollState())){
                    NativeProxyIngress(activity,data,"healthy",emptyMap())
                    NativeProxySettings(data,false){_,_->error("unexpected mutation")}
                }}
            }
        }
        val view=activity.findViewById<View>(android.R.id.content)
        val bitmap=Bitmap.createBitmap(width,height,Bitmap.Config.ARGB_8888)
        repeat(6){
            shadowOf(Looper.getMainLooper()).idleFor(100,TimeUnit.MILLISECONDS)
            view.measure(View.MeasureSpec.makeMeasureSpec(width,View.MeasureSpec.EXACTLY),View.MeasureSpec.makeMeasureSpec(height,View.MeasureSpec.EXACTLY))
            view.layout(0,0,width,height)
            view.draw(Canvas(bitmap))
        }
        check(original==data.toString())
        val colors=mutableSetOf<Int>()
        for(x in 0 until width step 8)for(y in 0 until height step 8)colors.add(bitmap.getPixel(x,y))
        check(colors.size>10)
        val file=File("build/screens/proxy-$width.png")
        file.parentFile!!.mkdirs()
        file.outputStream().use{check(bitmap.compress(Bitmap.CompressFormat.PNG,100,it))}
        controller.pause().stop().destroy()
    }
}

