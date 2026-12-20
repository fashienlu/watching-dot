# Watching Dot

Watching Dot 是一套面向自托管设备的服务控制台。它把 Windows 主机的服务、资源和录像，与 Android 端的通知、消息和文件互通放进同一个工作台。可以用 Windows 桌面入口、浏览器或 Android App，不必逐个打开软件或翻日志。

## 主要功能

| 功能 | 用途 |
| --- | --- |
| 服务总览 | 首页先看各服务的运行状态；启停、重启放在对应服务旁。 |
| 资源与历史 | 查看 CPU、内存和 GPU 曲线。CPU 曲线的「其他」归并阈值默认 3%，可拖动或手填。 |
| 录像与直播 | 在控制台打开监控直播，查看最早留存。中兴监控录像留在手机端，电脑桌面录屏单独管理。 |
| 消息中心 | 手机和电脑互发消息、文件；通知记录与 Windows 弹窗分开控制。 |
| 设备入口 | 在主区域管理已登记设备，使用可读设备名；通过已授权的桥接操作设备。 |

本仓库只维护 Watching Dot。折叠屏助手是独立项目，只负责手机内外屏相关功能，不纳入本仓库。

## 技术与部署

Watching Dot 的后端使用 Rust。Web（React）和 Windows（Electron + React）已有部署版本；Android（React Native）仍在独立验收，尚未替换正式版。业务代码优先用 TypeScript，Web 使用 Vite、Tailwind CSS 和 pnpm。

- [开发历程、技术选型和验收规范](DEVELOPMENT.md)
- [部署边界](docs/deployment.md) · [消息中心设计](docs/message-center.md) · [发布记录](CHANGELOG.md)
- [Rust 后端](rust-backend/) · [React Web 源码](frontend/react-console/)

面向私网与受信设备部署；仓库不包含真实账号、密钥、设备凭据、通知内容或录像。

<img src='brand/watching-dot.svg' width='64' alt='Watching Dot'/>
[视觉规范与验收](docs/visual-navigation.zh-CN.md)
