# Watching Dot

> 自托管跨设备服务控制台，集中管理主机、设备、消息、文件和自建服务。

**Windows · Web · Android**

[功能规范](docs/FUNCTIONAL-REQUIREMENTS.md) · [前端规范](docs/FRONTEND-DESIGN.md) · [全部文档](docs/README.md) · [示例预览](docs/examples/README.md)

## 下载公版预览（v69）

[GitHub Releases：Android · Web · Windows](https://github.com/l623174818/watching-dot/releases/tag/public-preview-v69)

| 平台 | 下载 |
| --- | --- |
| Android | [独立签名 APK](https://github.com/l623174818/watching-dot/releases/download/public-preview-v69/WD-Public-Android-v69-0.7.45-preview-SIGNED.apk) · [许可材料](https://github.com/l623174818/watching-dot/releases/download/public-preview-v69/WD-Public-Android-v69-with-notices.zip) |
| Web | [React 构建 ZIP](https://github.com/l623174818/watching-dot/releases/download/public-preview-v69/WD-Public-v69-React-Web-build-preview.zip) |
| Windows x64 | [安装 EXE](https://github.com/l623174818/watching-dot/releases/download/public-preview-v69/WD-Public-v69-Windows-x64-Setup-preview.exe) · [运行库许可](https://github.com/l623174818/watching-dot/releases/download/public-preview-v69/WD-Public-v69-Windows-runtime-notices.zip) |

[SHA256SUMS](https://github.com/l623174818/watching-dot/releases/download/public-preview-v69/SHA256SUMS.txt) · [制品与来源清单](https://github.com/l623174818/watching-dot/releases/download/public-preview-v69/RELEASE-MANIFEST.json)

Android/Web 与 Windows 后端对应 [v69 标签](https://github.com/l623174818/watching-dot/tree/public-preview-v69/public-preview/v69)，完整 Windows 安装器对应 [95ac08f 源码](https://github.com/l623174818/watching-dot/tree/95ac08ff0edbaa884d0fe25e6a76ea03fd52991b/public-preview/v69)（基于原标签补齐 WinUI 编译、安装器及许可）。

这是独立通用预发布：Android 已独立安装验收，Web 构建与测试通过，Windows 安装器已经实际 Windows 编译、安装/卸载测试；Windows GUI 交互、实际跨设备配对、Android 后台剪贴板、CopyBox 互操作尚未验收。Windows EXE 未做 Authenticode 签名；需自有已登记后台，不能直接替换个人生产版。发布页包含完整验证与许可说明。

## 产品范围

| 能力领域   | 功能范围（需求）                     |
| ---------- | ------------------------------------ |
| 设备与服务 | 授权设备、服务启停、独立健康检查     |
| 主机资源   | CPU、内存、磁盘、网络、GPU、历史记录 |
| 消息与通知 | 通知同步、跨设备消息、检索与筛选     |
| 数据互通   | 文件传输、续传、剪贴板               |
| 监控与媒体 | 独立录屏、摄像直播、历史录像         |
| 代理与诊断 | Codex Proxy、额度、健康与工具        |


## 文档导航

| 文档                                               | 内容与用途                                   |
| -------------------------------------------------- | -------------------------------------------- |
| [功能规范](docs/FUNCTIONAL-REQUIREMENTS.md)        | 独立功能合同：需求、约束、输入输出与验收条件 |
| [前端设计规范](docs/FRONTEND-DESIGN.md)            | 通用视觉与交互偏好；不增加、删减功能         |
| [功能毛坯示例](docs/examples/functional/README.md) | 不约束正式 UI 的能力层级与模拟操作           |
| [前端组件示例](docs/examples/frontend/README.md)   | 通用组件的实际渲染截图和交互样例             |
| [完整文档索引](docs/README.md)                     | 工程资料、历史决策及发布记录                 |

> 功能规范与前端规范是两份独立交付合同，可分别交给不同实现者使用。工程文档、部署资料与历史记录不构成第三套现行产品规范。遇到冲突，以对应类别的现行规范为准，且不能降低安全与授权边界。

## 示例预览

**功能毛坯**：仅展示功能层级与模拟数据，并非当前正式 UI 或上线结果。

<a href="docs/examples/functional/README.md"><img src="docs/examples/functional/overview.png" alt="Watching Dot 功能层级毛坯" width="880"></a>

**通用前端**：与产品无关的组件设计示例。

| 桌面 · 浅色 | 移动 · 深色 |
| :---: | :---: |
| <a href="docs/examples/frontend/README.md"><img src="docs/examples/frontend/desktop-light.png" alt="桌面浅色组件" width="610"></a> | <a href="docs/examples/frontend/README.md"><img src="docs/examples/frontend/mobile-dark.png" alt="移动深色组件" width="220"></a> |

## 工程与部署

| 层级     | 实现与入口                                                                    |
| -------- | ----------------------------------------------------------------------------- |
| 共享后端 | [Rust 后端](rust-backend/)                                                    |
| Web      | [React / TypeScript](frontend/react-console/) · Vite · Tailwind CSS · pnpm |
| Windows  | 原生 WinUI / C# / XAML                                                        |
| Android  | 原生 Kotlin / Compose                                                         |

技术选型以实际验证结果为准，不限制功能交付方式。折叠屏助手为独立项目。

- [开发历程](DEVELOPMENT.md)
- [部署边界](docs/deployment.md)
- [发布记录](CHANGELOG.md)

## 发布与验收

发布记录和实测结果用于判断实际完成情况，不以规范、候选构建或提出的需求代替验收。源码不含真实账号、密钥、设备凭据、通知内容或录像。
