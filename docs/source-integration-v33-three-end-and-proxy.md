# Watching Dot 三端与代理源码整合检查点

此检查点继承 Web v33.5 + Windows managed r2 分支 8594b92143e81e7e4a3cb5b5284afa67641eeb52，保留旧 Web、Windows 与 Android 提交历史，并只复用已独立审查的 Proxy v33.5 源码分支 241cfd6a9eb8476601e72559c02ae0b961636b2d 中 54 个 `integrations/codex-proxy/` 文件。不会覆盖父分支的 WD 文件；原 Proxy 单独分支仍保留。

## Android v33

当前真机已安装版本：`dev.watchingdot.wd_android.react`，versionCode 33，versionName `0.7.9-notice-preview`，ARM64。既有签名 APK 的 SHA-256：`B6791596616AA8E2B44335E636379F18878D465B2F3A83B3714AA4FA71915857`。本次将发布归档的30个 Android Compose 源文件、资源和 Gradle 构建文件逐字节比对到当前父 Git tree，30/30 一致，无重复上传。不是 v34 lab；不改变线上安装。Android 与 Rust JNI 接口保持原实现，已通过的测试及既有发布记录继续保留，真机附件互传等仍依单独验收，不宣称三端全部功能已收尾。

### 构建覆盖与明确缺口

- Compose 工程使用 JDK 17、Gradle 8.14、Android SDK 36、AGP 8.11.1、Kotlin 2.1.21；各依赖固定于现有 Gradle 配置。前端通知模板使用继承父分支的 `frontend/react-console/src/wd-notices.json`。
- 按 `android-compose/README.md` 的本地构建方式准备 WD_ANDROID_CORE（本机私有路由 Java 文件及 ARM64 Rust JNI），使用 `gradle :app:testDebugUnitTest :app:assembleRelease`。原 APK 内 JNI 的 SHA256 `A626111DD898577C4C3CBE499920D817C146DB0C0DA538289F811E12E54D1600` 与 v33 构建时注入的同名 ARM64 文件完全一致。
- 本检查点后续已找回并核实原正式 JNI Rust 源与对应原历史二进制，正式 v33 核心的三个源文件和锁已按原字节补入 android-compose/rust-android-core，详见 docs/android-v33-jni-source-proof.md。仍不上传二进制、私有 Java 路由、签名密钥、实际证书或用户配置；完整本地构建须提供私有部署材料、正确工具链和实际验收，未在本次重新编译。

## Web、Windows、Proxy

- Web v33.5 与 Windows r2 的版本、脱敏源差异及构建步骤见 `docs/web-v33.5-audit-source-checkpoint.md`、`docs/windows-managed-r2-source-checkpoint.md`。各自正式上线时间及真实验收记录保留。
- Codex Proxy 使用独立审计分支相同的已验证源码、pnpm 依赖锁、构建及合成测试，原路径 `integrations/codex-proxy/`。原账号密钥、使用记录、请求审计正文和运行数据库不在 Git 中。
- 不包含真实私有网络、设备路径、用户名、签名文件或消息记录。遗留部署位置以私有本机配置处理；脱敏副本与正式实际源码或二进制并非在所有文件上完全一致，需要本地配置和实际验收后方可发布。此次没有运行编译、生成推理、修改正式服务或 main。
