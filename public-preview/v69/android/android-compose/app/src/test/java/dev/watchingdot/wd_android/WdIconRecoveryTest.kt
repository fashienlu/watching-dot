package dev.watchingdot.wd_android
import android.app.Notification
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.drawable.Icon
import android.util.Base64
import org.robolectric.RuntimeEnvironment
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class WdIconRecoveryTest {
 @Test fun noLauncherAccessFallsBackToActualSmallIcon(){
  val c=RuntimeEnvironment.getApplication()
  val image=Bitmap.createBitmap(16,16,Bitmap.Config.ARGB_8888);image.eraseColor(Color.BLUE)
  val n=Notification.Builder(c,"test").setSmallIcon(Icon.createWithBitmap(image)).build()
  val icon=NativeCapture.icon(c,"dev.wd.synthetic.not.installed",n)!!
  val raw=Base64.decode(icon.second,Base64.NO_WRAP)
  assertEquals(4096,raw.size);assertEquals(NativeCapture.fallbackVersion(raw),icon.first)
  assertTrue(icon.first in (1L shl 52)..((1L shl 53)-1))
  assertEquals(icon,NativeCapture.icon(c,"dev.wd.synthetic.not.installed",n))
 }
 @Test fun absenceDoesNotInventIcon(){
  val c=RuntimeEnvironment.getApplication()
  assertNull(NativeCapture.icon(c,"dev.wd.synthetic.not.installed",null))
 }
 @Test fun fallbackVersionStableAndContentSensitive(){
  val a=ByteArray(4096);val b=a.copyOf();b[0]=1
  assertEquals(NativeCapture.fallbackVersion(a),NativeCapture.fallbackVersion(a.copyOf()))
  assertNotEquals(NativeCapture.fallbackVersion(a),NativeCapture.fallbackVersion(b))
 }
}

