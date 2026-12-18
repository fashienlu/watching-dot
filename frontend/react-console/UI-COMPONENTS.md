# Watching Dot Web controls

This branch captures the deployed Web frontend, not a replacement for the Android or Windows apps. The source-only base retains its existing sample backend; the deployed Web can use newer endpoints. Do not publish a self-hosted release until the matching portable backend and samples have been reviewed.

- React + TypeScript, Vite, pnpm, Tailwind.
- shadcn/ui New York v4 source from upstream revision b19754fa65a9b47d361d1c4c3d4167505fdaf41c. Included upstream MIT notice applies to the copied UI. Local imports and integration glue are adapted for this project.
- Use the official Sidebar, Button, Switch, Accordion, Dialog, Select, Table, and adjacent primitives. ECharts renders resource series; use the same neutral controls around it.
- A gray device check button is intentionally clickable before a check. Green means verified connected. Lifecycle actions remain gated by the server's actual service status and existing authorization.
- No production certificates, host details, archives, or account settings belong in source control.