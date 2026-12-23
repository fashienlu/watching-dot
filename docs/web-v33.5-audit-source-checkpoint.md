# Web v33.5 审计功能源码检查点（与 Windows 托管 r2 衔接）

正式 Web 上线：2026-12-23 12:19:15（北京时间）。此分支以 Windows 托管 r2 源码检查点 06a371073a6ac359d679a275723a2655165a24c3 为父提交；补入该 Web v33.5 真实发布源码相对于 v33.3 的必要增量。父提交的 Rust 管理审计实现已覆盖 Web v33.5 对应 ust-backend/src/codex_proxy_admin.rs，只去标识部署值；本地比较确认 Web 发布版与 Windows 托管版的共同 Rust 源仅 ntry.rs 与 main.rs 不同（后者包含新的托管生命周期），保留 Windows r2 版本，不回退至旧入口。独立 Proxy 本体源码仍位于已有 checkpoint/codex-proxy-v33.5-audit-20261223，本分支未合并 Proxy 源码。

## 功能与安全

- 请求正文审计面板、每 Key 启停与保留周期、筛选/分页及详情；默认开启、默认7天。账号额度与每Key token统计维持原口径。权限延续本机或本人受验证的 HTTPS 入口，非授权入口不可读取审计正文、查看或复制密钥。
- 没有上传任何审计正文、答卷、日志、运行数据库、认证配置、API Key 或真实网络地址。三个 Web 文件用保留域和合成测试地址代替实际部署信息，其余8个文件是正式发布源码的原始字节：
  - frontend/react-console/src/key-access.ts
  - frontend/react-console/src/key-access.test.ts
  - frontend/react-console/src/main.tsx
- 仅源级同步，无新构建、推理、用户操作或服务重启。该仓库脱敏副本不等于生产二进制，不能在未补齐实际部署值和复验的情况下公开部署。安卓真机附件验收仍独立进行。

## 可复现构建路径

1. 在 frontend/react-console 使用 pnpm@11.24.0 与已有锁文件执行 `pnpm install --frozen-lockfile`，然后 `pnpm test`、`pnpm build`。正式源码 package.json 与继承版本逐字节 Git blob 相同（61cf7e038d2defb36993563364b619b9bf029b65），pnpm-lock.yaml 继承自已有 Web 源码检查点（60ed161eb3446ebf921604c1d2d2909b551288ba），本次无依赖变动。
2. 将生成的 Web dist 复制到 rust-backend/web-react（不上传生成产物）；保留其他兼容资源，依 ust-backend/build.rs 提供对应 WD_WEB_RELEASE_DIR，并使用 `cargo build --release --locked --features bundled-web`。
3. Desktop host / WinUI 依父检查点的 `docs/windows-managed-r2-source-checkpoint.md` 构建。发布前必须用真正的授权入口、隔离合成数据测试权限和生命周期；不能把此检查点当成正式配置包。
