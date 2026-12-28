# Watching Dot

自托管跨设备服务控制台，面向 Windows 主机、Web 与 Android 客户端。折叠屏助手为独立项目。

## 现行规范（独立交付）

- [功能规范 FUNCTIONAL-REQUIREMENTS.md](docs/FUNCTIONAL-REQUIREMENTS.md)：产品范围、业务能力、输入输出、约束与可独立验收的结果。可以单独交给功能开发者，不依赖 UI 规范。
- [前端设计规范 FRONTEND-DESIGN.md](docs/FRONTEND-DESIGN.md)：颜色、布局、组件、图标、动效、鼠标/触控与视觉验收。不能新增或删除功能要求。

其他文档是工程实现、部署参考、历史决策或发布记录，不构成第三套现行产品规范。遇到旧描述与现行规范冲突时，按对应类别的现行规范执行；安全与授权边界不可降低。

## 工程与部署

- Rust 后端；Web React/TypeScript，采用 Vite、Tailwind CSS、pnpm；Windows 当前原生 WinUI/C#/XAML；Android 当前原生 Kotlin/Compose。历史实现及迁移背景见开发历程。技术选型以验证结果为准，不是功能交付限制。
- [开发历程](DEVELOPMENT.md) · [部署边界](docs/deployment.md) · [发布记录](CHANGELOG.md)
- [Rust 后端](rust-backend/) · [React Web 源码](frontend/react-console/)

发布记录和实测结果用于判断实际完成情况，不以规范、候选构建或已提出的需求代替验收。源码不含真实账号、密钥、设备凭据、通知内容或录像。
