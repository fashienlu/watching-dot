# WD Glass QA · 独立离线入口

本候选替代之前同包名的 QA 交付。文件为 WD-Glass-Offline-QA-v24-arm64.apk，18,614,295 字节。SHA-256 为 C92B9557D78E51D6A55309E4D9B077C1A7570D8DA9595E65A3034091FCB2E7DE。仅供 ARM64 视觉验收，不使用生产签名，不发布。

## 隔离证明

- Android applicationId 为 dev.watchingdot.visualqa，名称 WD Glass QA，版本 0.7.1 (24)，target SDK 36。独立组件 dev.watchingdot.visualqa/com.watchingdotmobile.MainActivity。与 dev.watchingdot.wd_android.react 使用不同包名和证书，不共享 UID，不申请恢复备份。系统分配独立应用数据目录。
- 仅保留一个 MAIN/LAUNCHER 入口。无快捷方式、通知监听服务、开机接收器、文件 Provider、生产桥接、生产 JNI 或配对证书。唯一 Provider 是不导出的 dev.watchingdot.visualqa.androidx-startup。保留 AndroidX ProfileInstallReceiver。
- 移除 INTERNET、POST_NOTIFICATIONS、RECEIVE_BOOT_COMPLETED。仅声明并使用本包的 DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION。关闭明文流量。DEX 和 JS 检查未发现原包名、生产桥接或监听服务标识。
- 聊天使用 48 条合成消息，无自动轮询。刷新仅读取本地样本，本机预览在内存加入一条消息，进程结束后重置。配对、附件上传和授权入口不执行真实动作。不要使用真实数据测试。
- 此包签名证书 SHA-256 为 6b1f4f9b33507fb521f5f57c17b3109da6da29dd3c8e80ef2dadb3b21fac76c2。使用一次性 QA 证书，后续重新签名不能原位升级本次 QA 包。

## 复现

1. 从 [v24 候选](visual-release-v24.zh-CN.md) 已应用视觉补丁的完整工程创建全新隔离副本。排除构建目录、日志、签名材料和以下源目录。不要对正式工程直接运行脚本。
   - android/app/src/upgrade
   - android/app/src/main/java/dev
   - android/app/src/main/kotlin
   - android/app/src/main/jniLibs
2. 在副本根目录使用 Node 执行本仓库 android-overlay/offline/prepare.cjs，将同目录 QaApp.test.tsx 复制到副本 __tests__。脚本保留原 App.tsx 供回归测试，生成 QaApp.tsx 并改用该入口。确认 index.js 导入路径。
3. 使用上篇的工具链和命令，NODE_ENV=test 运行 tsc --noEmit 与 jest --runInBand --silent。切换 NODE_ENV=production 执行离线 assembleRelease。只使用独立 QA 密钥，通过 apksigner sign 输出新文件，不在命令行或源码记录密码。检查 apksigner verify --verbose --print-certs、zipalign -c -P 16 4、aapt2 dump badging、aapt2 dump permissions、aapt2 dump xmltree --file AndroidManifest.xml。不要使用 install 任务。
4. 本轮类型检查、10 组 37 项测试、Release 构建、v2/v3 签名和 16KB ZIP 对齐均通过。签名前后 486 个原始条目无变化，仅新增三个签名条目。未部署生产，Web ZIP 哈希保持不变。
5. Flip 2 的 Agent-VScreen guide 和 status 已成功读取。指南未提供从 Big 安装本地 APK 的命令，未安装或启动。待通过授权渠道完成独立安装后，仅使用 Agent-VScreen 的 launch dev.watchingdot.visualqa，核对 QA · 离线对话，滚动、打开和关闭菜单、切换设置、返回聊天、刷新并用本机预览加入测试文本，确认没有权限弹窗及外发。结束用 done。禁止接管主屏，不卸载或清空现装版。真机流畅度、功耗与共存运行待实测。
