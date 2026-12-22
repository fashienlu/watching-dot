# Codex Proxy source checkpoint

Source upstream: https://github.com/mehdic/codex-proxy (MIT); local upstream baseline da828dafa0bb98a932e022edb608e6b35f0a8d9b. This directory is a reviewed source-only snapshot of the locally maintained deployment, not an upstream contribution or a deployable production archive.

Use pnpm 11.24.0 and Node >=20: pnpm install --frozen-lockfile, pnpm run build, pnpm test. Provide your own local runtime configuration and credentials. No actual keys, account identifiers, local addresses, .env, operational logs, state databases, node_modules, dist or signing material included.

Production on Dec 23 2026: API 0.0.0.0:18451, management loopback 18452. Legacy default unified as a normal key. Mock protocol, migration and quota tests passed; live inference statistics and external EasyTier reachability remain unverified. This checkpoint must not overwrite a running deployment.
