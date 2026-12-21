# Windows 子进程与 Web 入口

本目录是隔离版 Rust 入口。它使用联合候选已有的鉴权、CSRF、会话、TLS、资源查询、消息存储、附件校验及操作队列。构建脚本在全新目录复制源代码，并在路由定义前截断旧入口，生产启动参数和正式端口不再可用。WinUI 在启动时生成短期自签证书，私钥仅通过匿名管道传入。未安装系统证书、服务或浏览器运行时。

![已登录的 React 页面](integrated.png)
![在 WinUI 停用 Web 后的同一页面](revoked.png)

## 使用边界

- 默认监听 127.0.0.1:29468，启动时浏览器入口关闭。桌面设置中打开后按需查看本次凭据、证书 SHA-256 与地址。只在本机核对指纹，不要向系统信任库导入此临时证书。预览没有绑定 LAN 或公网。手机跨机直连尚不能在这个隔离包中验收。
- GUI 通过子进程标准输入和输出交换逐行 JSON。init 仅一次，接受 DER 证书和 PKCS8 私钥。status 读取快照，action 将操作交给共享队列，web 切换浏览器入口，exit 或管道 EOF 结束子进程。凭据只在开启 Web 的回执出现。端口占用时启动失败，不会接管占用者。
- 切换入口使用读写锁，在途浏览器请求最多等待六秒。关闭会清除会话，浏览器收到 HTTP 403 及 X-WD-Console: disabled 后卸载交互。设备通道仍需配对和有效令牌，管理端接口不享受设备通道豁免。重新打开需重新登录。关闭 Web 保留协议监听，退出 GUI 才释放端口。
- 数据目录为 %LOCALAPPDATA%/WatchingDot-Spatial-Preview/data。模拟录屏和文件服务只修改队列内存。消息传输启停使用独立 SQLite 存储。预览未启用 Windows 真实服务操作、代理管理写入、远程设备控制或生产网络入口。完整 Web 界面和权限在对应 Web 工程保留，隔离后的不可用服务不能据此认定正式联调通过。

## 复现

在仓库根目录先构建 frontend/react-console。准备独立联合版 Rust 源码（Big 上 WDJoint24/rust-bundle，脚本检查入口、队列、依赖锁和消息路由哈希），以及已有 GNU Rust 工具链、MinGW 与离线 Cargo 缓存。仓库早期 2 MiB 后端不能替代这些输入。

~~~powershell
./desktop-host/build.ps1 -Source $jointRust -Work $emptyBuildRoot -Toolchain $toolchain
$exe = Join-Path $emptyBuildRoot 'isolated/target/release/watching-dot.exe'
$env:WD_TEST_ROOT = $emptyBuildRoot
$env:WD_BROWSER_CHECK = '1'
$env:NODE_PATH = $playwrightModules
Push-Location desktop-host
try { node check.cjs $exe } finally { Pop-Location }
~~~

需要 Node、Git for Windows 的 OpenSSL、Edge 和 playwright-core。测试须在桌面候选退出后运行。每次使用全新 wd-isolated-* 合成数据目录，不读取用户的配对记录。浏览器仅允许测试地址，证书例外限定本次内存生成的公钥。去掉 WD_BROWSER_CHECK 可单独复核协议。

本次 Rust release 构建通过，编译器对旧模块未使用代码及过时 API 有警告。实测覆盖未授权读取、登录、错误 CSRF 拒绝、桌面启动后 Web 可见、Web 停止后桌面可见、合成配对、双向 8 MiB 文件逐字节一致、声明大一字节返回 413、关闭后管理请求拒绝而设备正常、重新开启旧会话失效及退出后端口释放。真实 Edge 页面通过登录和撤销检查。未运行框架横评。
