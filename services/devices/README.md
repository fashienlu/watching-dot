# Watching Dot device source snapshot

This is a source export for a private repository, not a release or deployment kit.

| Directory | Provenance |
| --- | --- |
| mixflip-receiver | WD 的 Big 端通知和消息接收服务；目录名保留历史兼容。源码以 Rust 接收端为主，早期 Node 实现仅供兼容与对照。 |
| zte-archive-gateway | Current native Rust archive gateway source. The build output at the source checkout matched the running native process binary. |
| zte-monitor/native | Most recent offload Android monitor source with native gateway protocol. Exact installed Android APK parity not verified. |
| zte-monitor/earlier-candidate | Earlier Android edge candidate. Reference only. |

## Device build notes

The ZTE Android project uses JDK 17, Android SDK 36, AGP 8.7.3, and RootEncoder 2.8.2 from JitPack; upstream RootEncoder source/artifacts are not bundled. Rust crates use edition 2024 and pinned Cargo.lock files. Native runtime configuration, Windows scheduled-task wrappers, media server configuration and production certificate material are out of scope. Do not substitute synthetic address fixtures for deployed networking.

## Data boundaries

No AppData content, credential files, keys/keystores, signed APKs, executables, third-party binaries/vendor trees, notification or chat records, recordings, logs, rollbacks, or archives are included. Site-specific address examples and a bearer-like fixture were replaced with synthetic values. Device identities/settings and pairings are provisioned locally and are not represented by this export. The first-party source is not a guarantee that every development flavor builds without omitted dependencies.
