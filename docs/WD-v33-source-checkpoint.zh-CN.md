# WD v33 source checkpoint (2026-12-23)

This source checkpoint extends v32, not a production release branch. It includes 18 source changes for native capture metadata and the separate Rust PDH VRAM fix. The eight local configuration/identity-bearing files excluded in v32 remain excluded. No credentials, signing materials, device data, SQLite databases, logs, generated artifacts or runtime configuration are committed.

- Android: Kotlin + Jetpack Compose. Native category/flags/template classification, stable notification identity/version, app icon cache, posted/updated/removed lifecycle, independent title and original time. Version 33 signed candidate installed in place; 16 actual inbound notifications verified with complete metadata. Reverse foreground messaging still awaiting activation; true device attachments and history positioning pending.
- Rust: bounded icon cache, stable capture updates, backward compatibility, authorization and pagination. Native PDH adapter dedicated GPU-memory counter deduplicated by adapter; 8 live/history metrics verified on production.
- Web: React/TypeScript/Tailwind with source icon, time, title, type, lifecycle filters. Standalone production Web v33 deployed; 56 tests passed.
- Windows: WinUI 3/C#/XAML with Rust backend; build passed, actual desktop lifecycle/GUI acceptance remains pending.

Tests: 33 Android, 24 Rust messaging, 56 Web; additional 3 Rust/5 Web VRAM checks, isolated notification lifecycle and 8 MiB boundary regression. Production version 33 + VRAM executable SHA256 48E71F539FE1027D74F8E5749D8246E282440EAA120B206CF5E17FDB7133B04B; production Android v33 candidate SHA256 B6791596616AA8E2B44335E636379F18878D465B2F3A83B3714AA4FA71915857. Do not treat this checkpoint as independently buildable or as evidence of full physical-device acceptance. Do not overwrite main or production from this branch without review.
