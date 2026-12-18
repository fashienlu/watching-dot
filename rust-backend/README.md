# Watching Dot Rust preview

Runs only on Big at https://127.0.0.1:19446/. The existing service on 18446 is not changed. Uses the current Vue build and a distinct cookie namespace.

Implemented natively: TLS, host validation, login/logout with scrypt-compatible credentials, form-token checks, login throttling, static assets, read-only service overview, authenticated OBS recording status Argus snapshot, and read-only SQLite service and resource history. Protocol probes not yet ported are marked unverified, not healthy. Operational routes are disabled in ordinary preview (501). The explicit fixture mode validates the six-service allowlist, the authenticated queue, single-operation interlock and receipts via the UI contract. Its mock changes no real service, uses only an in-memory event journal, and requires separate test credentials. There is no Node fallback.

Remaining parity gates: real Windows restart/hold adapter and durable operation log, WARN behavior and admin trust, notification inbox, OBS/live and reversible on-demand file/remote actions, browser and LAN/Tailscale/EasyTier regression under the production scheduled-task identity. Do not cut over until these gates pass.

Run `cargo test --locked`, `cargo build --locked`, then `node .\integration.cjs` on Big. The integration test starts a temporary loopback HTTPS process against a generated fixture account, uses the local CA, reads current status, verifies privileged routes cannot execute and stops the preview. It does not change production credentials or services.
### Native Windows controls candidate
Run the Windows control mode only on loopback with the existing production credentials: fourth argument `--windows-operations`. Ordinary preview remains read-only. This opt-in path uses the existing allowlisted PowerShell service task for fixed Windows tasks, writes the same manual-hold files, and waits for confirmed runtime status. It has not run production Start/Stop/Restart; do not use it in production or run both consoles as active controllers. Non-OBS services are only verified by relevant listening ports in this version; protocol-level readiness and release recovery still need acceptance.
