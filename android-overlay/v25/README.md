# Android 0.7.2 预览

本目录对应 v25 的独立 RN 工程。上级目录的旧版 App.patch、Navigation.tsx 只用于 v24，不能重复套用。原生代码、通知通路、权限和图标保持 v25 版本，候选没有 WebView。仓库仅保存界面差异、导航源码和测试，构建仍需本地 Android 工程及依赖。

## 交互与布局

- 启动进入与 Big 的对话。已配对且总开关开启时，前台自动拉取，成功后 8 秒重试，离线时 25 秒，忙时 750 毫秒后再检查。回到前台重新读取状态。仅标题区提供一次手动刷新入口。连接状态显示最近响应，离线仍保留历史和草稿。
- 消息按方向对齐，以蓝色区分本机，接收附件提供保存按钮。列表倒置，输入区和导航绝对定位，按实际测量高度给最新一行留空间。设置页在列表末端留同样空间。输入框多行滚动，文件选择器上限 8 MiB，帮助入口展开说明。失败或结果不确定时保留常驻回执，已确认成功的短提示 3.2 秒消失。
- 设置保留总开关、配对、通知读取及通知显示。关停前需确认，取消不改状态。侧栏滑入 225 毫秒，关闭 175 毫秒，只动画位移与遮罩透明度。左滑关闭、点遮罩、点关闭和系统返回均可退出。减弱动效时直接切换。打开期间隐藏底层无障碍节点。设置返回聊天时保留未发送草稿。

## 在独立工程复现

1. 从 0.7.2 v25 的隔离副本开始，核对 index.js 导入 App，并确认原生源集、JNI 和 v25 配置齐全。用 git hash-object 核对 App.tsx、__tests__/App-flow.test.tsx 和 Navigation.tsx 的 Git 对象前缀分别是 7897401、59a7a0c、532e1b0。当前目录用 $overlay 指代。在独立工程根目录运行以下命令，应用后前两个对象应为 4fa7c53、26f68b1。已执行重放比对，忽略 CRLF 差异后完全一致。

```powershell
git apply --check "$overlay\App.patch"
if ($LASTEXITCODE -ne 0) { throw 'Baseline mismatch' }
git apply "$overlay\App.patch"
if ($LASTEXITCODE -ne 0) { throw 'Apply failed' }
Copy-Item "$overlay\Navigation.tsx" .\Navigation.tsx
pnpm install --offline --frozen-lockfile
pnpm exec tsc --noEmit
pnpm exec jest --runInBand
Set-Location android
.\gradlew.bat --offline -I ..\verified-maven.init.gradle --max-workers=2 -PwdParallel=true -PwdUpgrade=true -PreactNativeArchitectures=arm64-v8a :app:assembleRelease
```

2. 本机使用已缓存的 Gradle 9.4.1、JDK 17、Android SDK 37、WD_LOCAL_NDK 指向 28.2.13676358、WD_VERIFIED_MAVEN 指向已校验的 React Android 与 Hermes 本地依赖。类型检查通过，Jest 10 组 38 项全部通过，含新增的窄屏侧栏关闭、底层辅助功能隔离、草稿保留与误发送检测。arm64 未签名 APK 构建成功，versionCode 25，SHA-256 为 359ABB4CEF02FF492CEBD7A5827EDB503863FE0B9A6BF7A8EA55F5A93B98DE71。未签名、安装或发布。

## 运行截图与滚动采样

下图由实际 v25 与候选 App.tsx 分别运行产生。仅测试工具用 React Native Web 替代平台渲染并模拟安全区与原生模块，阻断外部请求。参照 frontend/test-flip-preview-geometry.mjs 的 1224×2912，视口取整为 408×971 @3x，即 1224×2913，另测 320×660 @2x 暗色减弱动效。未复现系统栏、原生字体、键盘、真实折叠或 GPU 合成。

| 场景 | v25 | 候选 |
| --- | --- | --- |
| 聊天 | ![旧聊天](screens/before-408-light-chat.png) | ![新聊天](screens/after-408-light-chat.png) |
| 抽屉 | ![旧抽屉](screens/before-408-light-drawer.png) | ![新抽屉](screens/after-408-light-drawer.png) |
| 设置 | ![旧设置](screens/before-408-light-settings.png) | ![新设置](screens/after-408-light-settings.png) |
| 窄屏 | ![旧窄屏](screens/before-320-dark-chat.png) | ![新窄屏](screens/after-320-dark-chat.png) |

[深色聊天](screens/after-408-dark-chat.png)

复制 preview.cjs 和 area.js 到空白的测试目录。依赖仅放在此目录，使用 Edge 无头模式。传入候选和原版两个 RN 根目录，脚本运行时生成 PNG 并输出统计。

```powershell
npm install --ignore-scripts --legacy-peer-deps react@19.3.0 react-dom@19.3.0 react-native-web@0.22.0 esbuild@0.28.2 playwright-core@1.66.1
node preview.cjs $candidate $baseline
```

一次相同的 80 条模拟消息往返滚动，预热 30 帧后各采样 270 个 requestAnimationFrame 间隔。旧版与候选 P95 均为 13.5 毫秒，超过 25 毫秒均为 0。三个视口均未出现水平溢出。此结果仅适用于测试渲染器。

## 待真机复测

- 分别在测试设备旧版和候选上使用同一批合成消息，同一亮度与刷新率。预热后清零 gfxinfo，滚动 30 秒，开合侧栏与切换设置各 10 次，再采集 gfxinfo framestats，重复三轮比较 P95 与超过 1.5 个刷新周期的帧数。另测 30 秒空闲内存、CPU 与后台功耗。
- 折叠切换内外屏，横屏与分屏下调大字体、弹出键盘、展开附件帮助，确认输入、发送、最新一行以及设置最后一项可达。检查系统返回、读屏焦点、减弱动效以及暗色。核对切换时草稿无丢失。
- 在隔离测试端首次配对，断网重连，切换通知授权，关闭总开关时分别取消和确认，验证旧历史可读、发送不重复。双向测试空文件、8 MiB、8 MiB 加 1 字节和取消选择，检查落盘内容和回执。真实通知投递及权限跳转尚未验收。
