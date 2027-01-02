# Codeberg web UI

React chat SPA for Codeberg. Built with Vite (Node.js is build-time-only) and
served directly as static files by the Rust backend (`codeberg-d`).

## Prerequisites

- Node >= 22 and npm (build time only; users do not need Node.js at runtime)
- Running `codeberg-d --web-standalone-v1` (or `make run-web`) for the API

## Development

For UI work without an API key, run `make demo` from the repository root to start
`codeberg-d --web-standalone-v1` serving static `web-ui/dist` with the scripted
demo model on http://127.0.0.1:48190, or run `make demo ARGS=--dev-ui` to also
start this Vite dev server with hot reload on http://127.0.0.1:48190. See
[Demo agent for UI work](../docs/development.md#demo-agent-for-ui-work).

For an in-memory UI preview with no backend or model calls, run
`npm run demo --prefix web-ui` and open `http://127.0.0.1:5176/demo/` (its entry
and fixtures are excluded from the production build).

```sh
# Terminal 1 — pure-Rust backend + API
make run-web

# Terminal 2 — Vite dev server with HMR
cd web-ui
npm install
npm run dev
```

Vite proxies `/api/*` to `http://127.0.0.1:48088` (see `vite.config.ts`).

## Production build

```sh
npm run build    # output: web-ui/dist/
npm run typecheck
npm run test
npm run lint
```

Running `codeberg-d --web-standalone-v1 <port>` directly requires setting
`CODEBERG_WEB_ROOT` explicitly (for example `CODEBERG_WEB_ROOT=web-ui/dist`) to
serve the built SPA; `make run-web` and the launcher set it automatically, and
`make dist` bundles `web-ui/dist` into `libexec/web-ui/dist`.

## Code quality

Production `.ts` and `.tsx` files follow the ESLint rules in `eslint-rules.mjs`:
at most 199 lines per file and 50 lines per function (including comments and
blank lines), no trailing spaces, no repeated empty lines, one statement per
line, `prefer-const`, `no-var`, `eqeqeq`, and `@/` aliases for cross-directory
imports (no `../*` parent climbs and no `.js` extensions on internal imports).

`scripts/check-architecture.mjs` enforces zero circular imports (both value and
type-only), strict `src/shared/` isolation from `src/features/`, `src/app/`,
`src/docs/`, and `src/demo/`, no production imports from `src/demo/`, a clean
`src/` root, and no `.ts`/`.tsx` stem collisions inside a directory. Run
`make web-ui-check` from the repository root to lint, check architecture,
typecheck, test, and build the web UI.

## Layout

```
src/
  main.tsx              browser entrypoint and global CSS imports
  vite-env.d.ts         Vite type declarations
  app/                  root App shell, workspace panels, and metadata hook
  styles/               global Tailwind, motion, markdown, and theme CSS
  shared/
    api/                fetch helpers, polling, HTTP/error helpers, stale build reload
    hooks/              domain-agnostic React hooks
    ui/                 reusable UI primitives, dialogs, loading, and motion helpers
    utils/              generic formatting and type utilities
  features/
    canvas/             local Excalidraw canvas panel, sync, and editor
    chat/               chat view, activity/, composer/, loader/, messages/, rail/, sources/, tools/
    extensions/         MCP server and skill discovery/import UI
    learning/           knowledge/, review/, and settings/ slices
    models/             model catalog, overrides, and role settings
    projects/           project catalog, onboarding, indexing, and add/delete dialogs
    schedules/          scheduled runs and agent sleep wake-up views
    sessions/           session store, run transport, queueing, and chat switching
    settings/           settings shell, cleanup, resources, and tool settings
    setup/              initial setup routing and checklist
    themes/             appearance UI, palettes/, backdrop/, scene/, and svg/
    update/             app update status, dialogs, and restart flow
    usage/              token usage charts, history, and CSV export
    whats-new/          bundled release notes dialog
    workspace/          workspace shell, learning-indicator/, search/, sidebar/
  docs/                 canonical in-app user guide (content/*.md) and diagrams
  demo/                 in-memory demo transport and fixtures (dev only)
```

## Environment

Inherited from `backend/.env` when using `make run-web`:

| Variable | Default | Purpose |
|----------|---------|---------|
| `CODEBERG_WEB_PORT` | 48088 | Browser server listen port |
| `CODEBERG_WEB_ROOT` | `web-ui/dist` | Prebuilt SPA directory |
| `CODEBERG_HOME` | `~/.codeberg` | App storage and session data |

See [../docs/development.md](../docs/development.md) for full configuration.

## Interactive answers

Web chat agents can compose a UI in a fenced `json-render` block. To try the
fixture without a model, run `npm run demo` in this directory, open
`http://127.0.0.1:5176/demo/`, select **Where is chunking implemented?** and
switch between **Source matches** and **Chunk sizes**.

The renderer accepts the 36 components in the json-render shadcn catalog plus
`SearchResults`, `BarChart`, and `Flow`. Use a flat element map with children
referenced by ID, placing parents before children so partial responses render.
New answers use [SpecStream](https://json-render.dev/docs/streaming) inside the
existing Markdown fence (one JSON patch line per add operation). Previously saved
single-object JSON blocks remain supported.

Keep the catalog instructions in
`src/features/chat/messages/interactive-answers.ts` and the Rust agent prompt in
sync with `src/features/chat/messages/ui-registry.tsx` when adding components.
