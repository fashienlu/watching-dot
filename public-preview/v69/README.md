# Watching Dot 公版预览 v69

这是独立公版 Android、React Web 与 Windows 后端开发预览的经过审核的源码及构建输入快照，不是个人部署的更新，也不是完整 Windows 安装版。

## 功能

- Android 独立安装标识 dev.watchingdot.wd_android.public，版本 0.7.45-public-preview (69)。必须在自有后端显式登记安装 ID 和证明摘要，再确认私网 HTTPS 地址及证书 SHA-256；不会自动接入任何默认设备。
- 剪贴板路由与直接文件传输解耦。桌面仅回环本机，手机须登记，两端显式、持续授权；空闲 90 秒/撤销则失效，最多 10 MB 的文本和图片，不保存 WD 历史。发送幂等 ID 和 HTTP 回执在有限 TTL 内防误重放；最新值、去重和防回声，不保证断网历史投递。Android 普通应用仅前台可以访问系统剪贴板（Android 10+ 系统限制），Web 远程页面无剪贴板控制。Windows GUI 源码尚未构建；系统历史与 CopyBox 实际互操作尚未验证。
- 服务导航、消息入口、录像日期/半小时筛选和响应式界面保留。

## 验证状态

| 部分 | 实际结果 |
|---|---|
| Android ARM64 | Release 构建/LintVital、137 通过/1 既有真实配对夹具跳过，16 KiB 对齐；独立签名；实际手机独立侧装、虚拟屏服务/工具/设置及未配对注册页通过 |
| Web | 101/101、TypeScript、Vite 构建通过；Chromium 合成剪贴板回执/本机与远程边界 2/2 |
| Rust Windows x64 后端 | Release 实际编译；消息协议 34/34，Windows 41/41 隔离白名单测试及真实 TLS 启动 7/7 |
| Windows WinUI | 仅源码，精确 HTTP 模块 .NET 8 合成测试 10/10；完整 GUI、安装器、实际窗口尚未构建/验收 |
| 实际双端配对、后台与 CopyBox | 未完成，不宣称通过；不使用个人生产端口或个人数据作为测试 |

## 安全和分发

公版 Android 采用独立签名和包名，不会覆盖个人发行版。Windows 后端 ZIP 是开发者用已编译模块，不是能直接部署的服务，也不是完整安装器。应用的正式部署许可及端到端配对还需验收，保留项目上线保护。不得用此预览替换正在运行的系统。

每个实际源码与预构建输入的 SHA-256 见 BUILD-INPUTS.json，WinUI 源码独立清单 WINUI-SOURCE-ONLY.json。构建器依赖工具版本和发布制品 SHA 也在清单中。旧 Flutter/desktop React 静态文件是本次后端所实际读取、已审计的预构建输入；没有将其描述为本轮从源码重新生成。Flutter CanvasKit 的 8 个 JS/WASM 资源与官方 engine 1527ae0ec577a4ef50e65f6fefcfc1326707d9bf 完全一致。完整第三方许可见 third-party-notices/，同时作为分发 ZIP 的伴随材料。第三方许可证不构成对本项目代码新增的许可证授予。

## 构建结构

- android/: 包括 Android Compose 工程及 Rust JNI core 源码。使用 Android NDK r28c、Rust 1.101、Gradle 8.14、JDK 17、API36。先按 Cargo lock 构建 arm64-v8a core，布置 WD_ANDROID_CORE 为独立、含 jniLibs/arm64-v8a/libwd_android_core.so 的目录，再运行 testReleaseUnitTest assembleRelease lintVitalRelease。需要自己的签名密钥；不得分发或使用私有密钥。
- web/: pnpm install --frozen-lockfile、pnpm test、pnpm build（Node 需要支持 strip types）。使用实际同源认证后端。
- backend/: Rust/Cargo lock、核验过的 legacy-flutter-baseline、React 静态输入、desktop host 源码。设置 WD_WEB_RELEASE_DIR 为该目录的 legacy-flutter-baseline，使用 Rust 1.101 和 LLVM-MinGW 23.1.8 目标 x86_64-pc-windows-gnullvm 编译 cargo build --release --locked --features bundled-web --target x86_64-pc-windows-gnullvm。该制品仅开发者预览；不可跳过项目生产验收门槛。
- windows/: 被独立保留的 WinUI 源码候选，依赖 .NET 8/Windows App SDK；没有全量构建、无正式安装包。不要视为已验收可运行 GUI。

GitHub 预发布与这个标签的精确源码及构建输入关联，测试记录只陈述实际通过项，没有个人端口、设备身份、用户数据、私钥或正式部署配置。