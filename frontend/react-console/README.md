# Watching Dot React console preview

This optional console source refresh uses React, TypeScript, Vite, Tailwind CSS, Radix UI, Lucide and ECharts. It includes a customizable 37-widget dashboard, responsive sidebar and swipe drawer, animated floating navigation, light/dark/OLED themes, and service detail views. Data comes from the configured Watching Dot backend, not simulated production data.

## Build and test

Use the package manager specified in `package.json`:

```sh
pnpm install --frozen-lockfile
pnpm test
pnpm build
```

`WD_WEB_BASE` optionally sets the Vite deployment base; the default is `/`. `VITE_WD_TRUSTED_MAGICDNS` optionally identifies an explicitly trusted, exact private MagicDNS host for the client-side sensitive-key access gate. Neither variable grants server authorization, opens a listener, or enables public exposure. The backend must enforce authenticated sessions, endpoint authorization and private network access independently. Do not publish personal hostnames, keys or deployment receipts.

## Integration status

This is an optional React preview source, not a switch of the default public repository console. The existing Vue console remains the default. Some newer panels require backend endpoints not yet present in the public Rust backend, including `/api/dotmail`, `/api/adb/inventory` and `/api/webdav/mounts`; these features are not claimed as live in this preview. Missing or unauthorized endpoints are treated as unavailable rather than populated with invented data. Complete backend integration and deployment verification before switching the default console.
