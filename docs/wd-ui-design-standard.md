# Watching Dot 三端设计与验收准则（2026-12-23）

## 三端统一
- 功能以正式 Web 和统一 Rust 后端为基准；状态、按钮权限、服务登记、接口和实际数据一致，不重复后端、不登记非自建服务。
- 视觉令牌统一：跟随系统、浅色、AMOLED 纯黑三模式；无默认蓝色主强调；状态色只表达真实状态。统一图标语义、标题层级、间距、控件密度和反馈，不强制三端同一控件实现。
- 动效参考用户提供的 React Bits、DawnUI 等组件作品；同栈直接采用适配组件（确认许可与依赖），异栈原生重新实现相近交互与样式，不引入第二框架或套壳。优先流畅、其次低开销；测帧耗时和卡顿、响应性，避免阻塞 UI、全页面布局动画、过多重绘、长期高耗能或不必要依赖。轻量本地动效可取消，遵从系统减少动态效果。

## Windows
- Fluent 2 与 WinUI Gallery、CommunityToolkit、Windows Composition；WinUI 3/C#/XAML 原生窗口，Rust 后端。禁止 WebView/Electron/Tauri 桌面套壳。标题栏使用真正的 WinUI 扩展内容区及系统按钮，保留拖动、最大化、最小化、系统菜单、关闭/托盘行为、DPI自适应；与页面主题一致，不可白条割裂。
- 原生导航、列表、表单、弹层，并使用 Windows Composition 局部动画复现兼容的样式。关注窗口窄宽、宽屏、多显示器 DPI。
- 来源：https://fluent2.microsoft.design/layout ; https://learn.microsoft.com/en-us/windows/apps/develop/title-bar

## Web
- React + TypeScript + Tailwind CSS + shadcn/ui；React Bits 为适配动效库，DawnUI 适配组件可参考。Apple HIG 布局、层级与动效作视觉参考，不等同于 iOS 实现。浏览器原生 CSS transform/opacity 和局部交互状态优先；数据密集图表按容器宽度重排。
- 必须验证 320/375/768/1280px，按钮、筛选、图例、轴标、弹层无重叠、无整体横溢出；表格仅自身可滚动，长模型名和中文不遮挡，亮暗主题可读。
- 来源：https://ui.shadcn.com/docs ; https://developer.apple.com/design/human-interface-guidelines/layout

## Android
- Kotlin + Jetpack Compose Material 3，Material 3 Adaptive / Compose Samples / Compose Animation 原生实践。Rust 用在适合共享的核心；安卓权限等系统能力用原生 Kotlin，不WebView。
- Flip 2 折叠/展开、窗口尺寸、系统字体比例、横竖屏和安全区域适配；保持聊天默认首页，新控制台独立导航，紧凑单栏到宽屏多栏。原生组件向优秀跨平台动效参考，避免多框架、持续 GPU 动画。
- 来源：https://developer.android.com/develop/adaptive-apps/guides/get-started-with-adaptive-apps ; https://developer.android.com/develop/adaptive-apps/guides/foldables/make-your-app-fold-aware

## 上线验收
- 先独立真实渲染/浏览器测试和真实 API 权限行为，再正式版本升级；端到端与用户真实设备分别记录，不能以截图、构建或模拟代替真机验收。发布日志按北京时间时分秒，只在实际上线后记录。
