# Watching Dot Windows 桌面预览

解压完整 x64 ZIP 至可写文件夹，双击 WatchingDot.exe。保留 backend 和相邻资源文件。面向 Windows 10 2004（19041）或更新的 x64 系统。内附 .NET 与 Windows App SDK，无需商店、管理员安装或注册服务。当前为未签名预览，尚未在全新系统验证 VC++ 运行库可用性。若系统缺少运行库，请先核对 Microsoft Visual C++ x64 Redistributable 环境。

[服务总览](screens/services.png) · [设置](screens/settings.png) · [深色与折叠侧栏](screens/dark.png)

## 运行边界

- WinUI 3、C#、XAML 渲染本机窗口，系统通知区域仅使用 NotifyIcon 和标准菜单。Web 入口交给默认浏览器。Windows App SDK 的分发依赖含 WebView2 文件，桌面窗口不创建 WebView。
- 启动 backend/watching-dot.exe --desktop-preview，一条专用 UTF-8 JSON 行管道串行收发 init、status、web、action 和 exit。四项合成服务仅供隔离检查。Rust 决定权限和服务状态，界面按 controls 及当前状态禁用不适合的操作。关闭与重启需二次确认，成功短提示仅表示收到回执，失败提示常驻。窗口可见时每五秒刷新，内容相同则复用现有列表。
- 「设置 → Web 控制台」初始关闭。启用仅开放 https://127.0.0.1:29468/，核对证书 SHA-256 指纹后按需查看一次会话的登录信息。每次启动生成独立本机自签名证书，私钥只交给本次后台，不注册系统信任。关闭入口保留桌面后台。预览未对接正式服务或 Android 实机，未开放局域网或公网。
- 标题栏关闭隐藏窗口。双击托盘图标或菜单「打开 Watching Dot」还原。托盘「退出」向自建管道发 exit，关闭输入并等待退出，超时只处理同一 Process 对象。不会按端口、进程名或树清理其他服务。

## 复现

在本目录用 .NET SDK 8.0.428 和空白输出目录执行。配套 Rust 可执行文件应来自同一预览源码，包含嵌入的 Web 及 --desktop-preview 实现。

~~~powershell
dotnet restore -r win-x64 --source https://api.nuget.org/v3/index.json
dotnet publish --no-restore -c Release -r win-x64 -o $out
New-Item -ItemType Directory -Path "$out/backend"
Copy-Item $rustExe "$out/backend/watching-dot.exe"
~~~

核对 WatchingDot.pri、MainWindow.xbf 及 App.xbf 均在发布根目录。对一次性副本执行以下检查，确保 29468 空闲。仅测试时使用独立 LOCALAPPDATA。成功标记会写入程序目录，应在空白副本中检查，避免读取历史标记。

~~~powershell
$env:LOCALAPPDATA = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$p = Start-Process "$out/WatchingDot.exe" -WorkingDirectory $out -ArgumentList '--preview-captures' -WindowStyle Hidden -PassThru
$p.WaitForExit()
if ($p.ExitCode -ne 0 -or !(Test-Path "$out/capture-ok.txt")) { throw '联测失败' }
Get-Content "$out/capture-ok.txt"
Get-NetTCPConnection -LocalPort 29468 -State Listen -ErrorAction SilentlyContinue
~~~

Big 上 Release x64 通过。WinUI RenderTargetBitmap 保存实际合成状态页面，截图在打开入口前完成。随后验证开启、收到临时凭据、关闭、隐藏和还原后后台 PID 不变。进程退出码 0，退出后预览监听和自建 Rust 子进程均为 0。首次构建曾漏发 XBF 和 PRI，已将资源拷贝加入发布目标后重测。

待交互复核：人工点击标题栏关闭与系统托盘菜单、取消风险弹窗、身份验证失败后重新登录、长时间休眠恢复、不同 DPI 显示器间拖动以及干净离线系统启动。自动联测调用窗口隐藏及还原逻辑，不等于已人工操作托盘。暂无生产服务接管、真实设备联调、签名或正式安装包。
