# Open-source staging

Local review snapshot, not deployed or cleared for publication. Legacy receivers default to loopback. Direct private mode requires MIXFLIP_NOTICE_BIND and MIXFLIP_NOTICE_PEER, an explicitly configured certificate/key, and the existing per-device token. The reviewed local interface and exact admitted peer remain enforced. Do not upload the baseline archive. Android defaults and repository history still require cleanup.

## Android monitor
Set WD_MONITOR_ALLOWED_HOSTS at build time to a comma-separated list of exact private IPv4 addresses for your own recorder gateway. The empty value keeps local recording available and disallows connecting to a gateway. No hardcoded personal host or token is needed. RTMP test paths and port restrictions still apply; production HTTPS still requires the existing exact certificate pin and enrollment token. The old repository history is not included in this preview and is not cleared to publish.

## React web console
The current React/TypeScript/Tailwind console source is under frontend/react-console. Run pnpm install --frozen-lockfile, pnpm test, and pnpm build from that directory using the Node version required by the project tooling. It uses relative, same-origin routes; configure an authenticated Watching Dot Rust backend for real data. The source includes the Big notification history entry and Windows banner control. A clean frozen-lockfile build and all 22 tests passed. No production configuration, compiled files, dependencies, or local test utilities are bundled. This subtree review does not clear the historical repository, other services, or third-party licensing for publication.

## Export gate
The local export check is not a publication approval. It scans source files for accidental private-key headers, common provider-key formats, machine-specific paths or hostnames, and generated data. 270 files were checked before this entry was added. Treat Windows path placeholders as portability review items; a clean credential pattern scan does not clear repository history or licensing.
The discontinued Flutter Web client and its bundled font were moved out of the React release snapshot and retained separately. Watching Dot itself still needs its project license checked separately.
