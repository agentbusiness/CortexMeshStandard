# @cortex-ui/mesh-settings

Settings > Mesh: this computer and its network, this app's models that another app on this
computer serves now (`MeshStatus.handed`), Add a computer (an invitation), Join with one, and the
other computers, one line each with their apps (as their cards name them), chip, memory and
models, how they are reached, whether they may work here (`mesh.allow`) and Remove.

- **Plugin id:** `mesh.settings`
- **Slot:** `settings.mesh@1`
- **Build:** `npm run build` → `dist/` (`index.js`, `style.css`, `manifest.json`)

## How an app uses it

The app's package (`plugins/mesh/ui/settings-mesh`) keeps its own `package.json`, `tsconfig.json`
and `vite.config.mjs` (they name the app's `@cortex/sdk`) installs `@cortex/mesh-standard`; its `src/index.tsx` re-exports
`@cortex/mesh-standard/settings-mesh`.
