# Watching Dot 项目图标

唯一源图：[`watching-dot.svg`](watching-dot.svg)。白色 W 是监测波形，右上方的薄荷绿圆点是 Dot。圆点属于品牌，并不表示服务正在运行。

- Web：`frontend/react-console/public/watchdog-icon.svg` 是源图的原样副本，由浏览器标签和控制台侧栏共同使用。
- Android：`android/res/` 包含等价矢量及适配系统蒙版的启动图标。将资源合入 `app/src/main/res/`，清单的 `android:icon` 和 `android:roundIcon` 均指向 `@drawable/wd_launcher`。
- 后续桌面或移动平台：始终从源 SVG 输出平台格式，不另画。全彩图保持炭灰底、白色标记与薄荷绿圆点；按平台裁切，不拉伸。
- 色值：`#14161A` / `#FAFAFA` / `#43E5A5`。变更源图时一并更新 Web 副本和 Android 矢量。
