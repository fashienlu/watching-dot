# Watching Dot 0.7.2 界面预览

[Android 首屏、设置与侧栏对照及复现](../../android-overlay/v25/README.md) · [Web 交互、配置和测试](../../frontend/react-console/UI-COMPONENTS.md)

两端用蓝色区分当前入口、分隔线组织连续内容。悬浮导航独立于正文，玻璃效果限于导航和浮层。Android 保留 RN 与原生桥接，Web 保留 React 和 CSS。Windows 仍由服务端承担连接与鉴权。legacy-node/big-notice/win-tray.cs 是 MixFlip Companion 通知气泡，未找到独立现役 WD 桌面界面。未替换用户图标、通知链路或后端。

|视口|联合候选基线|本次预览|切换侧栏|
|---|---|---|---|
|390 × 820|![旧窄屏](old390.png)|![新窄屏](new390.png)|![侧栏](new390-toggle.png)|
|1280 × 820|![旧桌面](old1280.png)|![新桌面](new1280.png)|![收起](new1280-toggle.png)|
|深色|[390](new390-dark.png)|[320 减少动态效果](new320-dark.png)|[320 菜单](new320-dark-toggle.png) · [390 菜单](new390-dark-toggle.png)|

## 隔离验收

基于 99ad2c8（文件树与远端设计提交 1e7c9f3 一致），对照 Big 的 WDJoint24/web/dist 和 v25 App.tsx。此分支不含完整 Android 工程。仓库旧版 2 MiB 服务端不能验证联合候选的附件协议。Web 构建需配置当前配对标识才能发送，私网示例不可作为真实连接地址。

1. 在 frontend/react-console 运行 pnpm install --frozen-lockfile、pnpm test 和 pnpm run build。已通过 43 项测试，包括组件渲染和附件边界。Android 未签名 arm64 构建、类型检查与 38 项测试通过。
2. 在独立工具目录安装 playwright-core，将 NODE_PATH 指向该目录的 node_modules。仓库根目录执行 node tools/spatial-preview.cjs 基线dist绝对路径 frontend/react-console/dist 新截图目录。需 Edge。每页只读取本地构建与 32 条合成服务、60 个图表点，拦截所有请求。检查侧栏、Escape、标签往返、横向溢出及意外写操作。
3. Big 无头 Edge，预热一轮后每种宽度三轮、每轮 60 帧全页滚动。390px 前后 P95 均 13.4ms；1280px 基线 13.4–13.5ms，候选 13.4ms。各组超过 25ms 均为 0/180，横向溢出、脚本异常和写请求均为零。320px 深色减弱动效未检出背景模糊。此处仅描述界面回归，页面高度随排版而变，无法据此证明框架优劣或真机表现。
4. 联调待验。在隔离测试账户下以未配对、成功配对、断线重连顺序验证历史和草稿。双向收发 8 MiB 合成文件并核对摘要，超一字节应拒绝。用合成通知验证授权、关闭和重复投递。只读账号不得启动服务或管理密钥。模拟操作超时应常驻提示且不重发，取消高风险确认应无写入。折叠切换、软键盘、系统返回手势、原生帧耗时与功耗均未真机验收。

## 选型依据

[Android Hero Benchmarks](https://developer.android.com/develop/ui/compose/performance/herobenchmark) 在特定图片网格上报告 Compose 1.9 与 Views 同为 0.21% 卡顿，未涵盖本项目的聊天和 RN。[RN 性能文档](https://reactnative.dev/docs/performance) 区分 JS 与 UI 线程，支持将导航动画交给原生驱动。[公开 JS 框架评测](https://github.com/krausest/js-framework-benchmark) 侧重表格更新，未覆盖本项目图表和侧栏组合。[浏览器动画指南](https://web.dev/articles/animations-guide) 支持优先用位移和透明度。以上证据不足以推断某一框架在 WD 中更快。本轮不迁移业务。
