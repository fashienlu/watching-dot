# React console: portable backend compatibility

This source branch aligns the React front end with the deployed component set. It does not imply that the portable Rust backend implements every production-only route or that the private service configuration should be copied into the repository.

| Area | Explicit gap to close before release | Required acceptance |
| --- | --- | --- |
| React entry | Opt-in loopback preview serves the built React document and authenticated assets under /react/. | Run a full Windows browser smoke test; keep the existing login, CSP, and network restrictions. |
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

### Enable the local React preview

Build the existing console and the React package into their default dist directories.
From the portable console root, start the Rust backend with an explicit test account
file and add the --react-preview flag after it:

    watching-dot.exe <console-root> <local-test-cert.pem> <local-test-key.pem> <test-auth.json> --react-preview

Sign in at https://127.0.0.1:19446/ and then open /react/. Use a certificate trusted
for that localhost address. The option does not activate Windows service controls or
change the production server. The existing Vue build continues to provide the login
page. The React preview assets are not served when the option is absent.
