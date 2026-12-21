# Watching Dot · Android Compose 候选

独立原生工程采用 Kotlin、Jetpack Compose、Android 通知监听服务和 JobScheduler。入口是 com.watchingdotmobile.MainActivity。没有 React Native、WebView、剪贴板、相机或麦克风入口。沿用 dev.watchingdot.wd_android.react 应用标识以兼容既有登记，保留原 SharedPreferences、Android Keystore 别名、加密历史、SQLite 发件箱、Rust JNI 和监听服务类名。预览版本号为 0.7.5-compose-preview，versionCode 29。现有安装和配对数据未接触。同包升级还需原有签名与单独授权，当前未签名 APK 不可直接作为升级包。

## 离线界面

由 RenderTest 在 Robolectric 的 Android 14 环境以原生图形模式挂载实际 WatchingDot 组件，使用固定合成消息和空操作回调。没有连接 Big。截图覆盖应用内容，不含真实系统栏、输入法或折痕。

| 目标 | 运行截图 |
| --- | --- |
| Flip 2 内屏尺寸 1224 × 2912 | [聊天](screens/chat.png) · [侧栏](screens/drawer.png) · [设置](screens/settings.png) |
| 窄屏 320 dp，640 × 1320 | [暗色](screens/dark.png) |
| 紧凑横屏 480 × 360 dp，960 × 720 | [输入草稿](screens/compact.png) |

## 构建和复查

使用 JDK 17、Gradle 8.14、Android SDK 36、AGP 8.11.1 和 Kotlin 2.1.21。WD_ANDROID_CORE 指向本机可信 Android 源集的 main 目录。只导入 java/dev/watchingdot/wd_android/WdMesh.java 和 jniLibs/arm64-v8a/libwd_android_core.so。两项均未入库，前者含部署路由，后者须与原有 Rust v1 协议和 8 MiB 限额一致。该候选使用的原始 SO 的 SHA-256 为 A626111DD898577C4C3CBE499920D817C146DB0C0DA538289F811E12E54D1600。不要将本机配置、证书、签名、密钥、用户目录或 APK 加入 Git。

在本目录使用 PowerShell，先设置 ANDROID_HOME 和 WD_ANDROID_CORE。可选 WD_MAVEN_CACHE 指向可信的本地 Maven 仓库。依赖首次解析需要 Google Maven、Maven Central 和 Robolectric 的 Android 14、15 测试资源，准备齐备后可以加 --offline。构建任务只输出未签名 release。

```powershell
gradle --max-workers=2 -PwdRender=true :app:assembleRelease :app:testReleaseUnitTest
Get-FileHash app/build/outputs/apk/release/app-release-unsigned.apk
Get-ChildItem app/build/screens
Get-ChildItem app/build/test-results/testReleaseUnitTest -Filter *.xml
```

最终离线构建成功，检查 APK 包名、启动 Activity、权限、JNI 与架构，只有 arm64-v8a。构建时 APK 的 SHA-256 为 ACED92C77B4BA2788C73FB1BF32A1EDED29AA923E96BA149A48605438BDC0913。测试 15 项全部通过。ChatTest 覆盖文件大小、空文件、中断、授权、重试 ID 和监听交接。DeliveryTest 覆盖分批排空、失败尾部、任务停止、状态码及重试时间计算。RenderTest 包括五个 Compose 运行场景和一个 SharedPreferences 持久化限流测试。截图测试检查能够渲染，另经人工图像复核。未测真实设备帧率、耗电或网络时延。

## 交互复现

1. 默认显示 Big 对话。前台读取本机最近 100 条记录，已开启、已配对且有 events:read 时自动拉取，正常间隔 8 秒，离线间隔 25 秒，忙时延后 750 毫秒。前台拉取不重复发系统通知，离开前台停止轮询。标题仅一个手动刷新按钮。未配对时到设置点击配对 Big，使用既有设备标识和本机登记证明，首次授权由原有服务器流程处理。
2. 在底部输入消息，草稿保存在 Activity 的 ViewModel 内，设置往返与配置变更保留，进程退出不持久化。已确认后仅清除刚发送的那份草稿。相同内容重试复用未决 ID，文件与文字分别管理。成功回执约 3.2 秒后消失，失败与本机保存失败常驻到关闭或下一次操作。总开关关闭需二次确认。
3. 消息列表倒序，以 seq 为稳定键，输入区和导航悬浮。首帧按最小高度预留，再按实测高度和安全区避让。键盘弹出或高度小于 400 dp 时收起底部导航，通过菜单访问设置。原生抽屉支持手势、遮罩和返回，系统动画缩放由 Compose 处理。测试大字体、减弱动效、旋转、内外屏切换和键盘，检查最后一条及附件操作始终可见，选中文本不被手势抢占。
4. 输入框左侧加号只打开系统本机文件选择器。发送需 file:write，读取需 file:read。对空文件、恰好 8 MiB、8 MiB 加一字节、未知长度流和取消选择分别双向验收。上传检查长度与接收回执，保存前经 Rust 验证摘要，写入后重新读取逐字节比对。期间关闭 WD 后旧任务的操作票据失效。
5. 在设置中分别管理读取系统通知及显示 WD 通知。监听授权、监听连接、旧版交接与暂停分别呈现。关闭后取消 1704 和 1705，启用后恢复调度。清单声明 ACCESS_NETWORK_STATE、INTERNET、POST_NOTIFICATIONS、RECEIVE_BOOT_COMPLETED，两个服务由系统绑定权限保护。

## 通知回归门槛

沿用 v28 交接的通知监听与批次处理，去除诊断日志。WdNotificationListener 检查来源和唯一监听归属后，在工作线程写加密队列。临时任务 1704 与持久周期任务 1705 共用 WdClient.sync，每批最多 12 条，逐条校验 id、来源、目标、类型和序号后才确认出队。剩余队列继续在同一任务处理，成功完成返回无需重试。失败不重发已确认的条目，临时错误按系统退避。Delivery 在唯一网络入口检查持久化截止时间，对 429 和带 Retry-After 的 503 记录秒数或 HTTP 日期，缺省 429 等待 30 秒。新建 1704 设最小延迟，提早唤醒也不能提前联网。测试模拟 29 条消息分三批和第二批失败后剩余条目，另验证重读状态后在截止前一毫秒仍会拒绝请求。

以下需在另行授权的测试设备与测试端执行，本次未安装、未运行真机或触碰生产服务。每次换版均重新测量，不能引用旧版时延作为本版成绩。

1. 确认已配对、授权及监听唯一，队列为空，WD 不在前台且测试期间不打开。准备只含唯一随机标记的测试通知，记录发送时刻。保持系统自然调度，不强制执行 JobScheduler，不手动刷新。
2. 在 Big 按该标记验证实际入库恰好一条，记录首次入库与发送的时间差，13 秒后再次核对仍只有一条。记录设备与服务端时钟偏差，证据只留计数与耗时。监听回调、HTTP 成功和本地出队均不能单独替代入库验收。
3. 另测积压多批、离线恢复、429 与 Retry-After、WD 关停恢复、旧监听交接和系统撤权。验证不越过服务端截止时间，不重复投递，不丢失未确认尾部。独立核对 Windows 弹窗显示、去重和实际延迟，与 Big 入库时间分开记录。
