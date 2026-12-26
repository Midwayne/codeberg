# Codeberg web UI

React chat SPA for `codeberg-web`. Built with Vite, served by the Node HTTP server
in `agent/src/web/`.

## Prerequisites

- Node ≥ 22
- Running `codeberg-web` (or `make run-agent-web`) for the API
- Daemon (`codeberg-d`) for tool calls

## Development

For UI work without an API key, run `make demo` from the repository root. It starts
the daemon, the API server with a scripted demo agent, and this Vite dev server on
http://127.0.0.1:48190. See [Demo agent for UI work](../../docs/development.md#demo-agent-for-ui-work).

```sh
# Terminal 1 — API + static fallback
cd .. && make run-agent-web

# Terminal 2 — Vite dev server with HMR
npm install
npm run dev
```

Vite proxies `/api/*` to `http://127.0.0.1:48088` (see `vite.config.ts`).

## Production build

```sh
npm run build    # output: web-ui/dist/
npm run typecheck
npm run lint
```

`codeberg-web` serves `web-ui/dist` by default (`CODEBERG_WEB_ROOT`). The launcher
runs `make build-web-ui` as part of `make build-agent`.

## Code quality

Production `.ts` and `.tsx` files share the agent's ESLint rules: at most 199 lines
per file and 50 lines per function, including comments and blank lines. Trailing
spaces, repeated empty lines, and multiple statements on one line are rejected.
Tests and generated output are excluded. Keep logical steps separated and extract
focused hooks, components, and helpers as code grows; preserve functionality and
useful whitespace. Run `make agent-check` from the repository root to lint, check
types, test, and build both packages.

## Saved chats

The sidebar separates active and archived chats. The actions menu on each chat
lets you pin/unpin, archive/unarchive, or delete it. Use the header search button
or ⌘K/Ctrl+K to open a keyboard-navigable search dialog.
It searches titles and user/assistant message text across **all** chats, including
archived chats, with answers from the open chat listed first. Selecting a message
opens its chat and jumps to that message. Any chat can still be prompted normally;
pinning and archiving only change its sidebar organization. State is stored with
each conversation in `$CODEBERG_HOME/web-sessions/`.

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
    workspace.tsx   useChat + session sidebar + auto-save + branch
    chat.tsx        message list, prompt input, tick rail
    message-rail.tsx ChatGPT-style jump-to-prompt ticks on the right
    message.tsx     renders text, reasoning, tool parts
    tool-views.tsx  rich cards for daemon tools (search, grep, files, git, …)
  lib/
    sessions.ts     CRUD client for /api/sessions/*
    branch.ts       fork a transcript prefix into a new session payload
    commands.ts     fetches /api/commands for hook autocomplete
```

## Tool rendering

- **Search/index tools** — `search_code`, `hybrid_search`, `find_symbol`, `file_outline`, `get_chunk`, `search_graph` show path, lines, snippet cards (collapsed by default).
- **Graph tools** — `trace_path` and graph-backed `find_references` show hop/ref rows.
- **Lexical tools** — `grep` (and grep-fallback `find_references`) show match rows.
- **File/repo tools** — `read_file`, `glob`, `tree`, `repos`, etc. have tailored views; unknown tools fall back to JSON.
- **Reasoning** — collapsible when the model emits reasoning parts.

## Environment

Inherited from the parent `agent/.env` when using `make run-agent-web`:

| Variable | Default | Purpose |
|----------|---------|---------|
| `CODEBERG_WEB_PORT` / `PORT` | 48088 | API + static server port |
| `CODEBERG_WEB_ROOT` | `../web-ui/dist` | Prebuilt SPA directory |
| `CODEBERG_HOME` | `~/.codeberg` | Web session storage (`web-sessions/`) |

See [../README.md](../README.md) for full agent configuration.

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

Keep the web agent's catalog instructions in
`../src/core/prompts/interactive-answers.ts` in sync with
`src/components/chat/ui-registry.tsx` when adding components.
