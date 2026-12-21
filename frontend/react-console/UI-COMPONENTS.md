# Watching Dot Web controls

This branch captures the deployed Web frontend, not a replacement for the Android or Windows apps. The source-only base retains its existing sample backend; the deployed Web can use newer endpoints. Do not publish a self-hosted release until the matching portable backend and samples have been reviewed.

- React + TypeScript, Vite, pnpm, Tailwind.
- shadcn/ui New York v4 source from upstream revision b19754fa65a9b47d361d1c4c3d4167505fdaf41c. Included upstream MIT notice applies to the copied UI. Local imports and integration glue are adapted for this project.
- Use the official Sidebar, Button, Switch, Accordion, Dialog, Select, Table, and adjacent primitives. ECharts renders resource series; use the same neutral controls around it.
- A gray device check button is intentionally clickable before a check. Green means verified connected. Lifecycle actions remain gated by the server's actual service status and existing authorization.
- No production certificates, host details, archives, or account settings belong in source control.
## 控制台预览与回归

在 frontend/react-console 中运行 `pnpm install --frozen-lockfile`、`pnpm test` 和 `pnpm run build`。组件测试通过 Vite 中间件渲染实际 React 组件，不需要访问后台。匿名页面测试见仓库 tools/spatial-preview.cjs。只将合成状态交给浏览器，不连接生产服务。

- 服务页和工具页每 5 秒读取状态，页面隐藏时跳过，恢复可见或从浏览器缓存恢复时复查。操作前再次校验权限和服务状态。关闭或重启需确认，取消不发送请求。已确认的普通操作提示显示 3.2 秒，失败或未确认的回执常驻。模拟缺少页面校验、过期、服务忙、异常与未运行，核对按钮和说明。
- 在 320、390、1280 CSS 像素宽度核对运行中、异常和未运行三项同排。小屏菜单展开时背景不可操作，Esc 返回菜单按钮。窄屏底栏、刷新按钮和菜单可独立触控。切换深色、减少动态效果并重复滚动和开关侧栏。
- 设备工具按需检查，屏幕查看先确认。代理 Key 撤销需确认，管理请求必须校验表单凭证，显示已有 Key 还要求本机页面及服务端许可。私网入口分别读取构建变量 VITE_WD_EASYTIER_HOST、VITE_WD_TAIL_IP、VITE_WD_TAIL_DNS，填写主机名或 IPv4，省略协议和端口。未配置时 .invalid 为占位示例。
- Flip 2 互通沿用联合候选的 VITE_WD_FLIP2_PEER_ID 和可选 VITE_WD_FLIP2_LEGACY_PEER_ID。配置当前注册后，只可向它发送，旧注册仅展示历史。未配置时必须手动选择已配对设备，不推断接收方，不持久化选择。切换时有草稿或附件则先确认，取消保留原选择，确认清除草稿、附件和重试记录。测试 8 MiB 原样收发、超限拒绝、损坏下载拒绝、旧设备不回退。服务端需另行支持 8 MiB。所有 VITE_ 值可在浏览器中读取，禁止填写密钥或提交本机配置。
