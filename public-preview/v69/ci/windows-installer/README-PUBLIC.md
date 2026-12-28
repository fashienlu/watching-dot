# Watching Dot public preview — local deployment notes

This is a **source/installer candidate, not a released package**. It must not contain an existing Watching Dot database, owner names, endpoints, certificates, keys, tokens, private logs, or local configuration. The production app remains separate. A real release requires compiled, audited assets, matching immutable version/tag, SHA256SUMS and a release note. Synthetic fixture payloads must never be distributed.

## Intended Windows installation

- Extract the audited ZIP and verify the published SHA256SUMS through the official release page. The included manifest then verifies every payload file. It is not a substitute for verifying the release provenance.
- `Install-WatchingDotPublic.ps1` creates a per-user `WatchingDotPublic` installation with versioned immutable releases. It installs all actual WinUI, Rust host/backend, and self-contained dependency files, not just the launcher. It does not auto-launch programs, start services or change certificate trust. Existing versions are retained for rollback. Uninstall removes only program releases; public installation data/configuration is retained.
- The installed host must use the bundled sibling backend executable and independent public data root. Public port set: 28446 HTTPS control web, 28447 managed desktop local API; fixture ports 29446/29447. Tailscale Serve/Funnel and legacy private broker/service mappings are disabled until independently configured. The public app must never fall back to another owner's private instance.

## Explicit enrollment

The generic Android app uses a **separate package identity** and no compiled host or certificate pin. The app shows only a generated installation ID and proof SHA-256; the proof remains in its Android Keystore-protected storage. Do not send the raw proof or keys to anyone.

1. Provide owner-controlled TLS certificate and matching private key under the public installation's `data` folder; certificate SAN must include loopback and chosen private IPv4. The certificate must be trusted by the Windows system account that operates the app. The setup helper does not change trust stores. Verify certificate SHA-256 separately before enrollment.
2. `Configure-PublicEnrollment.ps1 -Mode Validate` checks certificate SAN, validity, key correspondence, chain trust and whether the private IP is actually assigned locally. Configure mode refuses if trust/address checks fail. Supply your own exact private IPv4 peer and the installation ID/proof hash shown by Android. The helper writes `public-ingress.txt`, locally generated `desktop-backend.json`, and `public-enrollment.json`; these remain local and excluded from release archives. Configure the endpoint `https://<owner-private-ip>:28446` and independently verified certificate SHA-256 in Android. The connection must enforce server identity and return a matching installation receipt.
3. Remote enrollment allows only the explicitly configured private source; no CIDR-wide or public listener access. `Revoke` removes the active registration; the server re-reads enrollment on protected requests and refuses old grants. Changing ingress or device registry requires restarting only the owned public backend.
4. Optional ADB registry: `data/public-adb-path.txt` is an owner-selected absolute local adb.exe path; `data/public-devices.txt` uses one validated entry per device with alias `zte`, `flip` or `tv`, exact private IPv4:port, expected device model, serial SHA-256, and display name separated by `|`. Do not provide these values to another owner. No ADB/device action is enabled without the records; identity must be verified before action. No unregistered mDNS/archive fallback.

## Release gates not yet satisfied

- Rust Android ARM64 needs actual aarch64-linux-android target standard library and complete NDK, followed by path-remapped build and new exact receipt test. The old personal .so cannot be repackaged because its compiled dependency paths expose local username. Real APK build/signature/16KiB alignment and valid/wrong/revoked enrollment acceptance are pending.
- Backend, Windows host and native public UI require actual integrated compilation; verify separate local/peer addresses, authenticated sessions, no private host/port fallback, Windows fresh install and uninstall, and certificate trust/owned-process lifecycle. Existing personal services must stay unaffected. New Web assets must be built from generic source before embedding.
- Public preview currently intentionally disables legacy private OBS notifier, fixed archive path access, private broker/VScreen task starts, unconfigured Funnel endpoints and unregistered service commands. Owner-configurable replacements and actual end-to-end acceptance are still required before claiming feature parity.

## Installer license terms

The single-file EXE installs only the per-user public preview. Running --install explicitly means you accept the applicable runtime terms, available with the download and in the installed notices folder. See https://aka.ms/WinSDKLicenseURL and the Windows App SDK/.NET notices. No system service or automatic launch is created.
