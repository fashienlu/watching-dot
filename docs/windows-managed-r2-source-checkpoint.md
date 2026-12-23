# Windows 托管 r2 源码检查点

正式上线：2026-12-23 13:57:08（北京时间）。WinUI 3/C#/XAML 桌面外壳以普通程序启动 Rust host，host 持有 WD Rust 后端子进程；窗口关闭到托盘保持服务，退出仅停止自己持有的进程。Web 管理入口默认开启，关闭不停止 Android 原生通知/附件路由。现有认证、系统管理和 Proxy 口径保持。隔离 fixture 使用 19446/19447/19450，不能接管现有进程。

## 源码范围与隐私

本检查点以 `checkpoint/wd-v33.3-web-source-20261223` 为父基线，只补充实际 Windows/Rust 生命周期及其相对于父基线的必要源码增量、Rust host 依赖锁与隔离测试。生产 DLL SHA256 `755A7D1BB7B456D8252AEE0EBA91D8D515642272328BDD4F58E90A8A87CEE93D`，Rust 后端 SHA256 `AAED63B415C26C1233AFF5EA7F4DA803C8B6B89E7B34262BAF6B7F7E0CF4629E`。这两个哈希标识正式二进制，并不声称本脱敏副本能产生相同字节的二进制。未上传任何运行配置、凭据、数据库、安装包、实际消息、学生数据、日志、生产迁移脚本或截图；Web 生产 v33.5 资源完整源仍依对应 Web 发布基线，不以此较早 Web 源码替代。安卓实机附件互传另待验。

为避免上传实际网络与主机路径，本分支中含部署值的源文件使用不可路由保留域 `wd-example.invalid`、虚构实验地址、`LOCAL_PATH_REQUIRED` 和 `LOCAL_DEVICE_PIN_REQUIRED`，不适合直接发布生产。网络测试中的合成地址保持相关地址类别；具体部署授权/地址/路径必须由用户本地安全配置恢复，不能从检查点自动配置。未经新的正式权限验证不得把占位值用于生产。详见下表。

## 构建顺序（本地授权设备）

1. 安装 Rust、Windows SDK、.NET 8 SDK；WindowsAppSDK、Community Toolkit、Windows SDK BuildTools 版本按 `windows-desktop/WatchingDot.csproj` 固定。Cargo 依赖用现有锁；Node 项目按锁使用 pnpm。
2. 获取对应 Web v33.5 的构建资源（该生产版本的前端资源不在本检查点上传范围）。设置 `CARGO_TARGET_DIR` 为源码根的 `target`，`WD_WEB_RELEASE_DIR` 为经验证的 Web 兼容资源目录，执行 `cargo build --locked --release --features bundled-web --manifest-path rust-backend/Cargo.toml`。
3. 将 `CARGO_TARGET_DIR` 设为 `host/target`，执行 `cargo build --locked --release --manifest-path host/Cargo.toml`。两个 exe 必须位于 `.csproj` 中相应相对路径。
4. 使用 `dotnet publish windows-desktop/WatchingDot.csproj -c Release -r win-x64 --self-contained true`。项目生成普通 exe，保留 XBF、PRI 和图标资源。
5. 仅在隔离临时根和未占用的 19446/19447/19450 上使用合成授权和本机受信证书进行检查。合成 `test-owned-backend.cjs`、`test-receiver-maintenance.cjs` 依赖 `openssl` 在 PATH 上，并要求测试二进制已构建。可执行单独的 `--verify-desktop` GUI 验收，禁止在正式服务运行目录执行。

## 已验证正式行为

正式候选原始本地源码的隔离测试通过真实窗口、Web 开关、三主题、托盘恢复、退出持有子进程及接收器恢复；随后真实正式切换约五秒，Web 双入口 HTTP 200，原 Proxy 与录像未中断。这个源码副本未重新编译或正式部署，脱敏替换后仅做静态核对。

### 源文件与原始上线源码的差异

- `windows-desktop/BigMessages.cs`：去标识部署地址、路径或其他本地值；不是正式源字节。
- `windows-desktop/MainWindow.xaml.cs`：去标识部署地址、路径或其他本地值；不是正式源字节。
- `host/src/main.rs`：去标识部署地址、路径或其他本地值；不是正式源字节。
- `host/src/managed.rs`：去标识部署地址、路径或其他本地值；不是正式源字节。
- `rust-backend/src/codex_proxy_admin.rs`：去标识部署地址、路径或其他本地值；不是正式源字节。
- `rust-backend/src/devices.rs`：去标识部署地址、路径或其他本地值；不是正式源字节。
- `rust-backend/src/entry.rs`：去标识部署地址、路径或其他本地值；不是正式源字节。
- `rust-backend/src/network.rs`：去标识部署地址、路径或其他本地值；不是正式源字节。
- `rust-backend/src/notifier_read_only.ps1`：去标识部署地址、路径或其他本地值；不是正式源字节。
- `rust-backend/src/probes.rs`：去标识部署地址、路径或其他本地值；不是正式源字节。
- `rust-backend/src/trusted_access.rs`：去标识部署地址、路径或其他本地值；不是正式源字节。
- `rust-backend/src/vscreen.rs`：去标识部署地址、路径或其他本地值；不是正式源字节。
- `test-owned-backend.cjs`：去标识部署地址、路径或其他本地值；不是正式源字节。
- `test-receiver-maintenance.cjs`：去标识部署地址、路径或其他本地值；不是正式源字节。
