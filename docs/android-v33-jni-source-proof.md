# Android v33 正式 Rust JNI 核心源码归档

历史构建原始源码已找回，且具备可核实的二进制对应关系。三个核心源文件按原字节复制，未做脱敏替换，也未重新编译：

- Cargo.toml SHA-256 `14B9804225CB3B6DA9F120C69F37352C4EC0CDEE4A30EADD644A0E26D40DA80C`
- Cargo.lock SHA-256 `A72879BD53BB229EE64C0B22FBD9904798AE595084D6A4F00FE0D86974E1109C`
- src/lib.rs SHA-256 `A7337C3B81C6C1B3631A0DF3415BF8475A4AF6C61F740E3F011A4E787871A6D7`
- 2026-12-20 06:37:03（北京时间）历史源文件最终修改，06:37:37 历史输出；Cargo 的依赖记录明示该 lib.rs，原历史 ARM64 JNI 输出 646208 字节，SHA-256 `A626111DD898577C4C3CBE499920D817C146DB0C0DA538289F811E12E54D1600`，与实际 v33 APK 内 JNI 完全匹配。历史测试 3/3 通过（cursor/sender、附件绑定/摘要、8MiB边界）。历史原始日志不上传。

## 本地构建

使用已安装的 Rust toolchain（edition 2024，含 aarch64-linux-android target），Android NDK 28.2.13676358。`Build-Android-Core.ps1` 是去除历史电脑固定工具链路径的可移植脚本，以 `-NdkRoot` 显式指向本机 NDK，可选 `-Offline`，Cargo 使用已包含的锁。历史链接器目标 Android API24。先执行 host 测试，再构建 release ARM64；脚本输出至本目录 target。这个可移植脚本经过静态检查，但未在本次源码同步重新执行；不同 Rust/NDK 环境可能影响二进制字节，正式发布需验证生成哈希及功能，不宣称新构建已通过。

构建后的 libwd_android_core.so 放进本地 WD_ANDROID_CORE 对应 `jniLibs/arm64-v8a/`。私有 `java/dev/watchingdot/wd_android/WdMesh.java` 路由仍由用户本地配置提供；其网络地址、凭据、证书和签名材料不上传。按现有 Compose Gradle 构建说明继续，不能直接发布未签名/未验收包。没有上传任何二进制、日志、生产出入库正文、主机路径或个人数据。
