# React console: portable backend compatibility

This source branch aligns the React front end with the deployed component set. It does not imply that the portable Rust backend implements every production-only route or that the private service configuration should be copied into the repository.

| Area | Explicit gap to close before release | Required acceptance |
| --- | --- | --- |
| React entry | Serve the built React document at /react/ and its assets below /react/assets/. | Login and static assets work; CSP and existing private-session boundaries stay in place. |
| Resources | Authenticated GET /api/resources/current now reads the latest fresh Argus sample via the existing read-only SQLite store. Check its deployment alongside the React entry. | The adapter preserves zero and omits unavailable fields; the portable collector still publishes only the fields it measures. |
| WebDAV | Add the /api/webdav/mounts family. | A fresh installation shares no folders. Registration, listing and download stay within explicitly authorized roots. |
| Monitoring archive | Add GET /api/services/obs-camera/native/archive and its per-recording route. | Missing integration is shown clearly; no fake archive or automatic copy to the console host. |
| Device tools | Port only approved operation routes (virtual-screen check, device diagnostics and optional camera/mic). | Missing or disabled integrations do not present active controls, issue a command, or capture anything. |
| Notifications | Add the Windows banner preference contract. | Toggling popups must not discard incoming notifications. |
| Mobile session | Port or explicitly omit the mobile console session endpoint independently of Web. | No weakening of sign-in or token boundaries to make a smoke test pass. |

## Verification

- Install locked front-end dependencies and run the package test command. It must include all source test files, not a hand-curated subset.
- Build the React package, then smoke-test the portable backend with and without integrations configured.
- Treat this checklist as a release gate. Do not merge the front-end migration to the release branch on UI tests alone.
