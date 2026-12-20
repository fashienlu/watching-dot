# Watching Dot · 视觉与业务验收

![Watching Dot](../brand/watching-dot.svg)

## 三端边界

- Android React Native 以聊天为首页。通过现有 WdNativeStatus 和 transfer 读取本地历史、配对与连接状态。未配对时引导进入设置，离线时保持草稿和已有记录。刷新仅触发现有 pull，已有忙碌和配对条件继续生效。消息、权限、附件和通知走原有桥接，导航不自行发请求。
- 外部控制台沿用 React、TypeScript、shadcn 和 Radix。服务和工具由 navigate 切换。已有快照读取驱动加载、就绪、错误和重试。控制操作继续使用原确认、pending 锁、结果回执及刷新。不得从玻璃层触发管理动作。
- Windows 后端负责设备连接、鉴权、消息持久化、状态与控制接口。优先原生、稳定、低延迟，服务端继续校验权限和状态。不得将未确认的本地动作显示为成功。此分支不调整接口、轮询、生产配置或通知链路。

## 导航与动效

先以 Android 定义交互，用平面正文和消息、圆角高对比选中态、白底品牌与轻阴影分层。底部胶囊和独立刷新键预留安全区。Android 采用静态高不透明度色层与 elevation，不采样消息背景。Web 只在支持时为底栏启用 8px 背景模糊。高对比、减少透明度、减少动态或不支持时保留实色。亮暗模式保持图标白底。

点菜单展开侧栏，点遮罩或选项收起，Android 返回键、Web 窄屏 Escape 可关闭。不劫持系统侧滑、纵向滚动或文本选择。桌面保留可折叠侧栏，窄屏保留原服务和工具标签。转场约 170–230ms，优先位移与透明度，Android 使用原生驱动，减少动态时直接切换。禁止常驻帧循环和整页模糊。

## 接入和复现

1. 基于 web-shadcn 48ee71f。此分支不含完整安卓项目。将 android-overlay/App.patch 以 LF 检出，在独立的 0.7.1 RN 项目根目录先执行 git apply --check 再 git apply。原 App.tsx Git blob 前缀 5db3350。复制 Navigation.tsx 至 App.tsx 同级，将 overlay 的 android/app/src/main/res 同路径合入隔离构建。运行 tsc --noEmit、jest --runInBand 和 aapt2 compile --dir android/app/src/main/res -o icons.zip。完整 APK 另行构建验收，禁止覆盖实测包。
2. 在仓库根目录运行 node brand/export.mjs。母版 100 单位，纯白 #FFFFFF，蓝色眼廓与绿色圆点。Android 旧版为 48dp 矢量，自适应为 108dp 前景，主体最宽约 64dp，圆形和方圆形遮罩检查留白。Web 品牌和 favicon 共用 SVG。其他平台以白底等比导出 16、24、32、48、64、128、256、512、1024px，Windows ICO 内嵌多尺寸。检查 16px 下眼廓与圆点可分辨。现有 legacy MixFlip 通知气泡不属于 WD 常驻托盘，不更改。
3. 在 frontend/react-console 执行 pnpm install --frozen-lockfile、pnpm test、pnpm build。分别验证 320、390、1280 宽度和明暗模式、放大字体、减少动态、键盘焦点与边缘安全区。服务和工具往返，检查末行可滚至底栏上方、刷新不会遮挡标签、菜单关闭后内容可点。
4. 同机同刷新率，先预热再重复三次，每轮滚动相同记录并开合侧栏和切换标签各十次。记录帧间隔 P95、超过 1.5 个刷新周期的帧数、空闲 30 秒 CPU 和内存。60Hz 对应 25ms，120Hz 对应 12.5ms。优先消除卡顿，再评估资源。回退顺序为关闭模糊、移除阴影、关闭动效。若超过基线波动范围须复测。Flip 2 仅允许 Agent-VScreen 隔离显示，无法访问候选包时标未验证。

## 隔离测量记录

使用 Edge 无头模式与 playwright-core。在临时目录安装 playwright-core，复制 tools/visual-bench.cjs 至该目录，执行 node visual-bench.cjs 旧版dist绝对路径 新版dist绝对路径。两版均由 Vite 构建，所有非静态请求被拦截并模拟 503。390×800 页面插入 160 行合成内容，每项采集 90 个 rAF 间隔。每 25 帧切换一次，标签切换包含页面挂载成本。单轮结果不能证明真机性能或统计显著性。

|项目|基线 P95 / 超过25ms|新版 P95 / 超过25ms|
|---|---|---|
|滚动|13.4ms / 0|13.4ms / 0|
|侧栏|窄屏无入口|13.4ms / 0|
|底栏标签|13.4ms / 4|13.4ms / 3|

空闲 1.5 秒 CDP TaskDuration 增量 1.87 → 1.80ms，布局和样式重算均为 0。转场结束 400ms 后动画数为 0。320px 下底栏与刷新键相距 10px。标签仍有长帧。以上为短测，完整三轮、真实数据、内存、安卓帧率与功耗未验证。RN 类型检查和 36 项测试通过，独立图标资源 aapt2 compile 通过。Web 类型检查、构建和 35 项测试通过。

Windows 备用资源见 brand/watching-dot.ico。可将 brand/export-ico.mjs 复制到上述临时依赖目录，在仓库根目录执行 node 指向该脚本的路径。未在本分支找到专用 WD 桌面或常驻托盘入口，不替换系统通知图标。
