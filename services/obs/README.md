# Windows recording services: sanitized source snapshot

This source-only reference does not reproduce the exact deployed binaries without site-local provisioning. No installers, registered-task XML, operational logs, credentials, recordings or runtime configuration are included. Example paths and security identities must not be used to operate an existing Windows install.

| Component | Verified deployment |
| --- | --- |
| Desktop recorder and replay supervision | Rust resident service supervises vendor OBS; recordings go to the D drive. |
| Desktop live stream | Rust producer supervises the separate vendor MediaMTX path. Existing Node producer is legacy/reference. |
| Retention | Native Rust cleanup is scheduled; only its source is included. |
| Global replay shortcut | Rust hotkey helper, separate from the OBS process. |
| OBS-window helper | Rust read-only window query was verified with the existing scheduled-task identity. |
| Windows platform adapter | Outer interactive bridge and fixed service operation guard remain PowerShell by design. |
| Older camera paths | Standby/legacy reference, not the active ZTE monitor. See device services for the native Android monitor and Rust archive gateway. |

OBS Studio, OBS Notifier, MediaMTX, rclone, Argus, Agent-VScreen, and Android platform tools are external dependencies and are not redistributed.
