# Watching Dot 0.7.1 v24 · 视觉候选构建验收

源版本 design/wd-glass 1e7c9f3。复用独立 RN v24 工程和现有 bridge，不含 APK、私钥、业务数据、构建日志或生产配置。此记录更新视觉规范中初次测试的编译状态。

## 复现条件与顺序

1. 在 Big 取 WDcx191752 完整工程副本，排除旧 build、.gradle、.cxx、.kotlin、日志和签名材料。保留源工程的锁定依赖、升级组件、arm64 Rust JNI 库和已核实的离线依赖。入口 App.tsx SHA-256 为 10FCEE78B3795A7D4E2FD1F45C2D85A24BC4909E6799F845B95FF6B55580E852。此仓库本身未包含整个 Android 工程。
2. 使用 JDK 17、Gradle wrapper 9.4.1、SDK 37、NDK 28.2.13676358。仅在构建进程设置 ANDROID_HOME 和 ANDROID_SDK_ROOT 指向 069 归档中的 sdk，GRADLE_USER_HOME 指向 WDg17，WD_VERIFIED_MAVEN 指向原迁移工程 .verified-maven。该目录仅提供 React Native 0.89.0 与 Hermes 依赖。应用源码均来自 v24。
3. 先用 NODE_ENV=test 运行 node_modules/.bin/tsc.cmd --noEmit 和 node_modules/.bin/jest.cmd --runInBand --silent。再在 android 目录用 NODE_ENV=production 执行下列命令。保留未签 APK 作为基线。

~~~powershell
.\gradlew.bat --offline -I ../verified-maven.init.gradle --max-workers=3 -PwdParallel=true -PwdUpgrade=true -PreactNativeArchitectures=arm64-v8a :app:assembleRelease
~~~

4. 在工程副本应用 android-overlay/App.patch 并复制 Navigation.tsx 和三个 res XML 到对应路径。重复上一步，输出 app/build/outputs/apk/release/app-release-unsigned.apk。用 zipalign -c -P 16 4 检查，使用单次 QA 测试密钥离线签名，再用 apksigner verify --verbose 和 aapt2 dump badging 验证。绝不使用正式密钥或自动安装。
5. Web 在 frontend/react-console 运行 pnpm test、pnpm build，将 dist 内容直接压缩。预发布必须沿用原有后端对模板占位符的处理。隔离浏览器脚本需要 playwright-core 和 Edge，在脚本所在目录安装依赖后执行 node tools/visual-smoke.cjs 前端dist路径。所有网络请求均被拦截，模拟状态接口，不访问真实服务。

## 结果

- 原工程留存 APK 与 v24 归档未签 APK 的 SHA-256 同为 57F93EDECDF812ADD4B540244B3A27A8E641A8D1D0805DA04486BD59C3618710。归档签名包 v2、v3 通过，仅多三个签名文件。
- ZIP 路径按大小写区分，用 PowerShell 7 运行 tools/compare-apk.ps1 左包 右包。重编基线 490 项中 488 项逐字节相同。libappmodules.so 和 libreact_codegen_safeareacontext.so 分别用 llvm-objcopy --remove-section=.note.gnu.build-id 处理后哈希也一致。
- 基线与候选各通过类型检查及 36 项测试。候选与重编基线仅 assets/index.android.bundle、res/8r.xml、res/m4.xml、res/Vg.xml 改变。DEX、Manifest、Rust JNI 及其余原生库一致。arm64-v8a、target SDK 36、0.7.1 (24)、16KB 对齐及 v2/v3 签名已验证。
- Web 35 项通过，构建成功。Edge 隔离预览测试 320、390、1280 宽度，含浅色、暗色、减少动态。刷新、侧栏、服务和工具切换通过，无未捕获脚本异常、写请求、页面横向溢出或结束后的持续动画。未接真实业务数据。
- 本次 WD-Glass-v24-arm64-QA.apk SHA-256 为 BB3311AD702932B847355D9607CA8873AF668A0A0E3796EB7EFD2FD4347D9BC2。WD-Glass-console-staging.zip 为 8AE7CE9082A6132385931B850AD8BCE1AFAF2F0881B9F53ABFF20C61BD8BD55E。重新签名会改变哈希。

## 上机限制

现装版本与 QA 包同包名、签名不同。不能覆盖安装，禁止卸载现装版或清数据。Agent-VScreen 只隔离显示，不隔离应用安装。Flip 2 上机前须另行准备独立包名并核实组件、Provider、桥接和数据隔离，或在独立设备验收。仅可通过 Agent-VScreen 访问 Flip 2。此次未安装、未连接手机，真实聊天、权限、通知、键盘、动效、掉帧、内存与功耗均待真机验收。
