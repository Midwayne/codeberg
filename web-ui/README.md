# Codeberg web UI

React chat SPA for Codeberg. Built with Vite (Node.js is build-time-only) and
served directly as static files by the Rust backend (`codeberg-d`).

## Prerequisites

- Node ≥ 22 and npm (build time only; users do not need Node.js at runtime)
- Running `codeberg-d --web-standalone-v1` (or `make run-web`) for the API

## Development

For UI work without an API key, run `make demo` from the repository root to start
`codeberg-d --web-standalone-v1` serving static `web-ui/dist` with the scripted
demo model on http://127.0.0.1:48190, or run `make demo ARGS=--dev-ui` to also
start this Vite dev server with hot reload on http://127.0.0.1:48190. See
[Demo agent for UI work](../docs/development.md#demo-agent-for-ui-work).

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
at most 199 lines per file and 50 lines per function, including comments and
blank lines. Trailing spaces, repeated empty lines, and multiple statements on
one line are rejected. Tests and generated output are excluded. Keep logical
steps separated and extract focused hooks, components, and helpers as code
grows; preserve functionality and useful whitespace. Run `make web-ui-check` from
the repository root to lint, typecheck, test, and build the web UI.

## Saved chats

The sidebar separates active and archived chats. The actions menu on each chat
lets you pin/unpin, archive/unarchive, or delete it. Use the header search button
or ⌘K/Ctrl+K to open a keyboard-navigable search dialog.
It searches titles and user/assistant message text across **all** chats, including
archived chats, with answers from the open chat listed first. Selecting a message
opens its chat and jumps to that message. Any chat can still be prompted normally;
pinning and archiving only change its sidebar organization. State is stored with
each conversation in `$CODEBERG_HOME/projects/<id>/web-sessions/`.

## Follow-ups while working

The composer stays available while the agent works. **Thinking…** appears in the
chat while waiting, reasoning, or using tools, and disappears when response text
starts appearing. Press Enter to queue a follow-up, including attachments;
queued messages run in order and can be removed.

Use the arrow beside a queued message, or the small **Steer** action beneath the
composer, to use an instruction immediately. Steering stops the current response
and starts a new turn with the instruction and the partial conversation so far.
**Stop** pauses queued messages until you resume them. After a response fails,
retry it before the queue continues.

Queues stay with their chat when switching chats, but are held in browser memory;
refreshing the page clears unsent follow-ups.

## Layout

```
src/
  components/
    workspace/      useChat + session sidebar + auto-save + branch
    chat/           message list, prompt input, tick rail, tool cards
  docs/             canonical in-app user guide (content/*.md)
  lib/              API clients, state hooks, formatting, theme palettes
  shared/           pure browser-safe types and helpers
```

## Tool rendering

- **Search/index tools** — `search_code`, `hybrid_search`, `find_symbol`, `file_outline`, `get_chunk`, `search_graph` show path, lines, snippet cards (collapsed by default).
- **Graph tools** — `trace_path` and graph-backed `find_references` show hop/ref rows.
- **Lexical tools** — `grep` (and grep-fallback `find_references`) show match rows.
- **File/repo tools** — `read_file`, `glob`, `tree`, `repos`, etc. have tailored views; unknown tools fall back to JSON.
- **Reasoning** — collapsible when the model emits reasoning parts.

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
`SearchResults`, `BarChart` and `Flow`. Use a flat element map with children
referenced by ID. Place parents before children so partial responses can render.
New answers use [SpecStream](https://json-render.dev/docs/streaming) inside
the existing Markdown fence. Each line adds the root, initial state or one
element. The chat keeps the raw fence so citations, tool calls and multiple
UI blocks stay in transcript order. For example, this switch reveals a code
snippet.

```json-render
{"op":"add","path":"/root","value":"box"}
{"op":"add","path":"/state","value":{"details":false}}
{"op":"add","path":"/elements/box","value":{"type":"Stack","props":{"gap":"sm"},"children":["toggle","code"]}}
{"op":"add","path":"/elements/toggle","value":{"type":"Switch","props":{"name":"details","label":"Show code","checked":{"$bindState":"/details"}}}}
{"op":"add","path":"/elements/code","value":{"type":"Text","props":{"text":"return count + 1","variant":"code"},"visible":{"$state":"/details"}}}
```

Previously saved single-object JSON blocks remain supported.
Each block owns its state. Saved answers replay the original spec. Edits reset
when the block unmounts. The renderer allows local state changes, form
validation and local screen navigation. External links require confirmation.
Images must be inline raster data. Password inputs, custom classes, regex
validation and overlays that open on load are disabled. Keep specs within
100,000 characters, arrays within 100 entries and trees within 24 levels.
The renderer also bounds expanded trees and watcher writes.

Keep the catalog instructions in
`src/shared/prompts/interactive-answers.ts` and the Rust agent prompt in sync
with `src/components/chat/ui-registry.tsx` when adding components.
