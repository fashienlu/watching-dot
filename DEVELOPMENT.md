# Watching Dot · 开发历程与规范

## 2026-12-18 · 各端独立选型
- 不再为了跨平台而统一框架、组件库、界面源码或发布节奏。Web、Windows、Android 分别按本端流畅度、CPU／内存及耗电选型，独立验收和发布。
- 跨端只统一必要的协议、数据语义和设备权限边界。可以复用成熟代码或保持设计语言相近，但不得成为强制依赖；旧版的统一跨端要求由本节取代。
- Android 当前 RN 版本保留为基线；Kotlin + 原生 Views 是独立的轻量对照方案，手机后台以 Kotlin 调系统 API 为主。是否迁移以同一台 Flip 2 的冷启动、滚动帧时间、内存和等条件息屏耗电为准。Big 的 Rust 服务不随 Android 选型变动。


本文件记录项目的设计决定、变更原因与验收要求。项目定位和使用场景见 [README](README.md)，实际发布见 [CHANGELOG](CHANGELOG.md)。这里记录的是目标及验收基线，不把提出的要求算作已完成。

## 开发历程

- **从服务控制台扩展到跨设备工作台。** 首页先展示所有服务的运行状况，操作放在对应服务旁。增加资源历史、监控直播、消息与文件互通；折叠屏助手单独维护，不进入本仓库。
- **Flutter + Rust 阶段。** 前端曾选用 Flutter 统一体验，Rust 管理服务及设备接口。Web、Windows 和 Android 保持核心功能一致，不要求像素级复刻。早期使用 Material 3，之后采用液态玻璃设计语言。
- **2026-12-15 · 新选型：React 三端。** 以后不再以 Flutter 作为目标前端。保留 Rust 后端和现有数据、接口和权限边界；原版只作迁移对照及回滚。现行版本不等于已迁移版本。

## 2026-12-15 · 三端技术规范

| 端 | 技术 | 项目约束 |
| --- | --- | --- |
| Windows | Electron + React | 与 Web 复用 React 界面；桌面打包后可独立打开。依赖系统的能力留在 Rust 或最小权限的原生桥接；渲染进程不直接获得 Node 或系统权限。 |
| Android | React Native | 原生界面，不用 WebView 套完整网页。通知监听、受信设备连接、文件与剪贴板沿用必要的 Android 原生能力；界面和业务优先 TypeScript，不强行重写原生桥接。 |
| Web | React | 独立浏览器入口，接现有 Rust API，不新增一层业务后端；持续覆盖桌面宽屏和手机窄屏。 |

**样式规范：** Web 和 Windows 的共享 React 界面使用 Tailwind CSS 管理布局与组件样式。主题变量统一管理颜色和间距，保留液态玻璃设计语言；少量浏览器原生样式留在 CSS。Android 共享设计变量，但由 React Native 负责原生样式，不直接加载浏览器 CSS。

**包管理：** Watching Dot 的 JavaScript / TypeScript 工作区默认使用 pnpm，固定 pnpm 版本并提交 pnpm-lock.yaml；安装、构建和测试统一通过 pnpm。Rust 和 Android 原生部分仍分别使用 Cargo 和 Gradle。

**开发与上线顺序（2026-12-15 更新）：** 三端从同一阶段并行创建和开发，各自保留独立的构建、验收与回滚入口。哪个端先完工并通过自己的验收，就先上线哪个端，不等其他端；未达标的端保留现行版本。

三端优先共享 **TypeScript API 类型、业务规则、状态逻辑和设计变量**。Windows 与 Web 尽量共用同一套 DOM 组件；Android 用 React Native 的组件实现相同流程，不直接复用 HTML/CSS。以成熟应用结构、组件和工具为先，不重复造轮子。这次不增加 macOS、iOS、小程序或浏览器插件。

迁移验收：按现有控制台核对总览、服务入口、资源曲线、监控、设备与消息；Android 另测通知授权、网络切换和内外屏。Windows 实测安装与关闭窗口不影响后台服务，同时对照旧版测常驻内存；Web 实测宽窄屏；Android 实机校验签名升级、授权与原有数据。逐端验收后再切换正式入口。

## 长期开发原则

- 自研后端与常驻服务优先考虑 Rust；如果迁移会把整体变复杂，选结构更简单的方式。OBS 等现有第三方组件只做集成，不重写内部实现。
- Windows 和 Android 以独立产品交付，另提供 Web 入口。关闭界面不应中断录制、采集或其他常驻服务。
- 保持三端设计语言一致，按设备调整布局。液态玻璃不应牺牲可读性和流畅度；深色避免偏蓝底。
- 新需求按日期追加，写清适用端和验收标准。验收区分已验证、未验证和已知问题；构建通过不等于上线验收通过。

## 开发要求与验收基线

### 2026-12-15 · 安卓体验六项要求

本节记录项目新增的长期要求，参考金标联盟与 Android 的公开指南。以下是 **Watching Dot 自己的验收清单**，不表示所有条目已实现、已通过，也不表示项目已取得金标认证。按现有版本逐项改进，不要求为此升级 Flutter、替换组件库或接入厂商专属能力。

1. **折叠与窗口切换不断档。** 在 MIX Flip 2 内外屏切换、旋转、分屏和窗口缩放时检查：内容和主要操作完整、文字不缺失、视频等比显示；在系统允许的情况下保留页面、滚动位置和草稿。实际看到文字及服务列表才算通过，只有图标不算。参考：[大屏应用 UX 体验标准](https://dev.mi.com/xiaomihyperos/documentation/detail?pId=2040)。
2. **按可用宽度安排导航和操作。** 窄屏用底部主导航，宽屏用侧栏加主内容区；设备管理在主区域切换，不另开页面；启停和重启贴近对应服务。弹窗、表单与按钮不随宽屏无限拉伸。参考：[大屏应用 UX 设计指南](https://dev.mi.com/xiaomihyperos/documentation/detail?pId=2041)。
3. **系统栏和键盘不挡关键控件。** 背景可延伸到状态栏和导航栏区域，但发送键、底部开关和弹窗关闭入口必须可见、可点。分别验收手势导航、三键导航和键盘展开。参考：[Android Edge-to-Edge 指南](https://developer.android.com/design/ui/mobile/guides/layout-and-content/edge-to-edge)。
4. **按需申请权限，通知与弹窗分开。** 启用通知同步时才说明并请求系统授权；拒绝或撤回不影响其他功能。Windows 弹窗开关只控制显示，关闭后仍能接收并保留通知记录。剪贴板开启后无需逐次确认，Android 仅在 WD 前台读取；说明范围、接收设备与暂存时长。参考：[通知权限标准](https://dev.mi.com/xiaomihyperos/documentation/detail?pId=2249) · [剪贴板权限标准](https://dev.mi.com/xiaomihyperos/documentation/detail?pId=2225)。
5. **真机测流畅度、待机开销和恢复。** 复测切页、滚动和打开监控；记录卡顿、息屏期间待机耗电，以及锁屏或换网后的通知恢复、漏发和重复。不可见的图表、预览与装饰动画不得无意义地持续刷新。采用同机同条件的前后对照，不把项目测量值冒充联盟门槛。参考：[金标认证维度](https://dev.mi.com/xiaomihyperos/documentation/detail?pId=1481)。
6. **让状态可读、控件可操作。** 在线、启动中、连接未确认等状态有明确文字，不只靠颜色或图标。TalkBack 能读出控件名称及状态；深浅色主题和系统大字号下仍可阅读、操作。参考：[金标联盟信息无障碍标准](https://dev.mi.com/xiaomihyperos/documentation/detail?pId=2031)。

后续新增或变更按日期追加；实际发布记录另见 [CHANGELOG](CHANGELOG.md)。

## 0.7.2 UI preview

[Android and console screenshots, interaction contracts, build and regression notes](docs/spatial/README.md)

## Three-platform preview

[Native Compose and WinUI candidates, Web entry control and notification regression](docs/three-platform-preview.md)
