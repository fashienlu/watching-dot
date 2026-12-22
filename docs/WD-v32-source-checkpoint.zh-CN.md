# WD v32 源码检查点（非正式发行）

本分支继承此前的通知/三端预览源码分支，暂存本次已审查的 161 个新增或修改源文件。仅为继续开发与合并准备，不是生产发布，也不保证可从本分支独立完整构建。正式 Web v32 已单独上线；Android v32 已覆盖但实时互通尚待验；Windows 自包含界面已生成，但新版 Rust 桌面入口未整合。本机部署配置、签名、数据库、记录、运行文件、生成缓存和账户凭据不上传。

以下文件包含本机身份/内部地址配置，暂不覆盖远端旧版本或写入本机版本，下一轮应先改为外部配置或脱敏，再合并：
- rust-backend/src/devices.rs
- rust-backend/src/entry.rs
- rust-backend/src/notifier_read_only.ps1
- rust-backend/src/probes.rs
- rust-backend/src/trusted_access.rs
- rust-backend/src/vscreen.rs
- windows-desktop/BigMessages.cs
- frontend/react-console/src/main.tsx

需继续：合并以上文件的无敏感版本、安卓本地原生核心的可复现构建、桌面后端入口、Rust资源编译产物的生成流程、代理和监控源码归属与正式验收。不要用此检查点替换线上环境。
