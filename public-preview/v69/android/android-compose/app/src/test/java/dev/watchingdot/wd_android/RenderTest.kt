package dev.watchingdot.wd_android

import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Looper
import android.view.View
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import java.util.concurrent.TimeUnit

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "zh-rCN-w408dp-h971dp-xxhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class RenderTest {
    @Test fun persistedRateLimit() {
        val app = org.robolectric.RuntimeEnvironment.getApplication()
        val store = app.getSharedPreferences("synthetic", 0)
        Delivery.rememberLimit(store, 429, "90", 1000L)
        Delivery.rememberLimit(store, 503, "5", 1200L)
        val reopened = app.getSharedPreferences("synthetic", 0)
        val err = org.junit.Assert.assertThrows(WdClient.TransportError::class.java) {
            Delivery.checkAllowed(reopened, 90_999L)
        }
        check(err.retryAt == 91_000L && err.code == 429)
        Delivery.checkAllowed(reopened, 91_000L)
    }

    @Test @Config(qualifiers = "zh-rCN-w390dp-h844dp-xhdpi")
    fun phone() = render("phone390", width = 780, height = 1688)
    @Test @Config(qualifiers = "zh-rCN-w740dp-h900dp-xhdpi")
    fun expanded() = render("fold740", width = 1480, height = 1800)
    @Test fun conversation() = render("chat")
    @Test fun darkConversation() = render("dark-chat", dark = true)
    @Test fun settings() = render("settings", settings = true)
    @Test fun darkSettings() = render("dark-settings",dark=true,settings=true)
    @Test @Config(qualifiers = "zh-rCN-w320dp-h660dp-xhdpi")
    fun narrow() = render("dark", true, width = 640, height = 1320)

    @Test @Config(qualifiers = "zh-rCN-w480dp-h360dp-land-xhdpi")
    fun compactLandscape() = render("compact", width = 960, height = 720)

    private fun render(name: String, dark: Boolean = false, settings: Boolean = false, 
                       width: Int = 1224, height: Int = 2912) {
        val controller = Robolectric.buildActivity(ComponentActivity::class.java).setup()
        val activity = controller.get()
        val sample = listOf("路线已经整理好了。", "周末行程.txt", "可以帮我整理一下路线吗？", "沿河步行十分钟就到车站。", "从博物馆过去方便吗？", "好，留出两小时看展。", "我们周六上午出发吧。")
        val messages = sample.mapIndexed { i, body -> Message(100L - i, i > 1 && i % 2 == 0, body, i == 1) }
        val state = Snapshot(true, true, setOf("events:read","message:write","file:read","file:write"),
            messages, "listener-ready", true)
        val actions = Actions({}, {}, {}, {}, {}, {}, {}, {}, {})
        activity.setContent { WatchingDot(state, true, false, if (name == "compact") "稍后见。" else "", null, null, actions, dark, settings, themeMode=if(settings)if(dark)"dark" else "light" else null,changeTheme=if(settings)({_:String->}) else null) }
        val view = activity.findViewById<View>(android.R.id.content)
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        repeat(6) {
            shadowOf(Looper.getMainLooper()).idleFor(100, TimeUnit.MILLISECONDS)
            view.measure(View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY))
            view.layout(0, 0, width, height)
            view.draw(Canvas(bitmap))
        }
        val palette = mutableSetOf<Int>()
        for (x in 0 until width step 10) for (y in 0 until height step 10) palette.add(bitmap.getPixel(x,y))
        check(palette.size > 5)
        if(dark){
            val black=palette.contains(android.graphics.Color.BLACK)
            var total=0;var blackSamples=0
            for(x in 0 until width step 10)for(y in 0 until height step 10){
                total++;if(bitmap.getPixel(x,y)==android.graphics.Color.BLACK)blackSamples++
            }
            check(black && blackSamples>total/4) {"Dark rendering should expose a substantial pure AMOLED black base"}
        }
        if (System.getProperty("wd.render") == "true") {
            val file = File("build/screens/$name.png")
            checkNotNull(file.parentFile).mkdirs()
            file.outputStream().use { check(bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)) }
        }
        controller.pause().stop().destroy()
    }
}
