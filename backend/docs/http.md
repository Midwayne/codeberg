# HTTP API (`codeberg-d`)

Project-aware endpoints and compatibility behavior are described in [Projects](../../web-ui/src/docs/content/projects.md).

The loopback Rust server indexes, searches, executes tools, and serves the
browser runtime in process with no Node.js runtime dependency.

The daemon restores the project catalog; each active project serves one or more
repos through internal `CODEBERG_ROOTS` records. With no projects it stays idle.
Each repo has a stable key; search results and grep/glob hits
carry it, and tools accept it as `repo`.

## Standalone browser listener

`--capabilities` reports `"backend": "rust"` and `"web_standalone": 1`.
Passing `--web-standalone-v1 PORT [--paired-controls-v1]` binds
`127.0.0.1:PORT` directly as the browser listener alongside the search API.
Without it the daemon only serves the search API below.

With a nonempty `CODEBERG_WEB_ROOT`, the browser listener serves public `GET`
requests outside `/api/` from that UI directory. Only point it at public build
files. It rejects parent traversal and symlinks below the root. Existing files
are immutable for one year. SPA navigation falls back to a revalidated
`index.html`, except missing files under `/assets/` return 404. `/canvas`
retains its restrictive content security policy. If no `index.html` exists, the
router serves a minimal HTML shell.

When `--paired-controls-v1` is passed, the daemon reads the version 1 paired
`search` and `update` control handoff JSON over stdin (two distinct nonzero
loopback ports and 64-character lowercase hex tokens, at most 256 bytes, closed
within five seconds) and serves `/api/settings/tools` and `/api/update/*`
directly in Rust without placing control URLs or tokens in the environment or
browser replies.

Standalone runtime configuration comes from the environment:

- `CODEBERG_WEB_ROOT` — public UI build directory for `/`, `/docs`, and `/canvas`.
- `CODEBERG_SESSION_BACKEND` — session store backend (`auto`, `json`, or `sqlite`).
- `CODEBERG_DAEMON_URL` — loopback daemon URL used for local canvas callbacks (default `http://127.0.0.1:<CODEBERG_HTTP_PORT>`).
- `CODEBERG_DEMO_AGENT` / `CODEBERG_DEMO_DELAY_MS` — optional scripted demo mode (`1` enables demo execution without provider credentials).
- `CODEBERG_MODEL`, `CODEBERG_WEB_USE`, `CODEBERG_LEARNING_USE`, `CODEBERG_SEARXNG_URL`, `CODEBERG_MCP_*`, `CODEBERG_DBMCP_*`, `CODEBERG_SCRIPT_*`, and configured provider API keys are read directly in process by the native runtime and never exposed in HTTP responses or logs.

All browser routes and model execution run natively inside `codeberg-d`
(`codeberg-llm`, `codeberg-agent`, `codeberg-mcp`, and `codeberg-learning`):

| Area | Routes / operations |
|------|---------------------|
| UI, docs, and canvas shell | `GET /`, `/docs`, `/canvas`, static assets (traversal/symlink checks and `/canvas` CSP) |
| Projects and health | `GET/POST /api/projects`, `PATCH/DELETE /api/projects/:id`, `POST /api/projects/pick-directory`, `POST /api/config/open-directory`, `GET /api/project/status`, `POST /api/project/retry` |
| Setup, models, commands, citations | `GET /api/setup`, `GET/PUT /api/models`, `GET /api/commands`, `GET /api/meta`, `GET /api/source` |
| Saved chats and chat search | `GET/PUT/PATCH/DELETE /api/sessions*` (JSON and SQLite), message pins, `GET /api/chat-search` |
| Active runs, journals, SSE | `POST /api/chat` admission and streaming, `GET /api/chat/:chatId/run`, `GET /api/chat/:chatId/stream?after=`, `POST /api/chat/:chatId/stop`, recovery and persistence |
| Schedules and background queues | `GET/POST /api/schedules`, `DELETE /api/schedules/:id`, bounded startup discovery; starts tick loops only for projects with pending work |
| Local views and settings | `GET /api/extensions`, skill preview, `GET/PUT /api/canvas/*`, `/api/settings/canvas`, `GET/PUT /api/settings/themes`, `POST /api/themes/generate`, `GET /api/settings/usage`, `GET /api/settings/resources`, `POST /api/settings/cleanup`, Knowledge and Learning routes under `/api/learning*` |
| Paired launcher controls | `GET/PUT /api/settings/tools`, `GET /api/update`, `POST /api/update/check`, `POST /api/update/restart` |
| Native model execution | In-process chat turns, tool/subagent/decision loops, theme generation, and codebase study runs |

Standalone routes enforce loopback `Host` checks (`invalid_web_request`),
same-origin `Origin` checks on mutations, `Cache-Control: no-store`, JSON
`Content-Type` validation, `X-Codeberg-Project` selection (defaulting to
catalog `defaultId`, 404 on unknown project, 400 on duplicate header, 409 during
project deletion), and SSE UI Message Stream v1 headers
(`content-type: text/event-stream`, `cache-control: no-cache`,
`x-vercel-ai-ui-message-stream: v1`, `x-accel-buffering: no`, `x-codeberg-run`,
`x-codeberg-status`). On shutdown (`SIGTERM` / `SIGINT` or `Ctrl+C`), the daemon
closes active schedulers, runs, and MCP pools before exiting.

When a reconnect identifies a run whose journal and initial chat snapshot are
being saved, status and stream reads wait for those writes. A discarded
admission returns 404 for status and 204 for the stream. On success, both readers
use the admitted run ID and the stream honors the requested cursor. If Stop
arrives during those initial saves, the run records its user abort without
calling the model and replays that abort to the original stream, reconnects, and
retries; if a save fails after Stop by request ID, status returns 404 and later
retries of that request ID return 409.

## Endpoints

| Method | Path | Purpose |
|--------|------|---------|
| `GET` | `/health` | Daemon + indexer status |
| `GET` | `/resources` | Cached resource usage and history (loopback only) |
| `POST` | `/resources/clients` | Register a local web PID for monitoring |
| `POST` | `/resources/refresh` | Queue a background disk refresh |
| `GET` | `/search` | Vector search (see [Search](#search) below) |
| `GET` | `/tools` | List registered read-only agent tools |
| `POST` | `/tools/call` | Run a tool: `{"name":"grep","args":{…}}` |

With no embedding model configured, `/tools` omits `search` and `hybrid_search`;
calls to those tool names return HTTP `404 NOT_FOUND`. Exact-text, file, chunk, symbol,
and graph tools remain registered. `CODEBERG_VECTOR=false` explicitly disables
embeddings even if `CBERG_MODEL` is inherited. The launcher exposes this mode as
`codeberg --no-vector`.

`GET /projects` and successful project-deletion responses include a top-level
`vectorsEnabled` boolean for the configured launch mode. This response metadata
is available before any indexer starts and is not stored in `projects.json`.
The browser runtime preserves it so the UI can hide routine indexing notices when
embeddings are disabled; actionable project errors remain visible.

### `GET /health`

```json
{
  "status": "ok",
  "pid": 1234,
  "ready": true,
  "indexing": false,
  "chunks": 12345,
  "version": "0.1.0",
  "vectors_enabled": true,
  "repos": [{"key": "codeberg", "ready": true, "chunks": 12345}]
}
```

- `ready` — bootstrap finished and at least one repo is searchable.
- `progress` — optional active repository/stage counts: `{ "repo": "codeberg", "phase": "embedding", "completed": 1500, "total": 2600 }`. Embedding/finalizing counts chunks; graph counts files. A zero total means the workload is still being determined; in the `counting` phase `completed` is then the number of files scanned so far.
- `indexing` — bootstrap or a watched update is building the index and graph. File tools remain available; index-only requests return `503 NOT_READY` promptly during that work.
- `pid` — daemon process ID, used to attribute resource usage for a local daemon.
  A remote daemon's PID must not be interpreted on the client's machine.
- `vectors_enabled` — `CBERG_MODEL` + `CBERG_INDEX_PATH` are configured; when
  `false`, vector search returns `501 NOT_IMPLEMENTED` but chunk-only tools
  (`find_symbol`, `file_outline`, `get_chunk`) still work.

### Resource monitoring

Resource monitoring details: [Storage and resources](../../web-ui/src/docs/content/storage.md). Resource
requests read cached samples; CPU collection and disk scans run on independent
background loops. `after=<timestamp>` requests incremental history.

### Search

```
GET /search?q=<query>&k=10[&repo=<key>][&path_glob=<glob>][&kind=<kind>][&min_score=<0-1>]
```

| Parameter | Default | Description |
|-----------|---------|-------------|
| `q` | _(required)_ | Natural-language query |
| `k` | `10` | Max results |
| `repo` | all ready repos | Restrict to one repo key |
| `path_glob` | — | `*.go` matches at any depth, `/main.go` only at the root, and `!tests/**` excludes the tests directory |
| `kind` | — | Chunk kind: `function`, `method`, `class`, `struct`, `interface`, `window`, `section`, `key` |
| `min_score` | — | Minimum similarity score (0–1). Non-finite values return HTTP 400. |

Response:

```json
{"results": [{"id": 1, "score": 0.9, "repo": "codeberg", "path": "src/main.go", "symbol": "main", "start_line": 10, "end_line": 25, "snippet": "..."}]}
```

### Errors

Failed requests return structured JSON:

```json
{"ok": false, "code": "NOT_FOUND", "message": "unknown repo \"web\" (available: api, ui)"}
```

`code` is stable for programs; `message` explains the cause and how to recover,
and is shown to the model and the user.

| HTTP | Code | Typical cause |
|------|------|---------------|
| 400 | `MISSING_QUERY` | `/search` without `q` |
| 400 | `INVALID_K` | `/search` with bad `k` |
| 400 | `INVALID_ARGS` | Tool args failed JSON schema or validation |
| 400 | `UNSAFE_PIPE` / `UNSAFE_SED` | Disallowed pipeline or sed script |
| 403 | `FORBIDDEN` | Path escapes repo sandbox |
| 404 | `NOT_FOUND` | Unknown tool, missing chunk/id, indexer not found |
| 501 | `NOT_IMPLEMENTED` | Vector search when `vectors_enabled` is false |
| 500 | `INTERNAL` | Unexpected server or indexer failure |
| 500 | `IO_ERROR` | Filesystem or indexer I/O |
| 504 | `TIMEOUT` | Subprocess or indexer timeout |

Successful tool calls return HTTP 200 with `{"result": …}` even when a subprocess
stage exits nonzero (e.g. `rg` finding nothing) — check `exit_codes` in pipe results.

### `GET /tools`

Lists registered tools with JSON Schema metadata:

```json
{
  "tools": [
    {
      "name": "grep",
      "description": "Search file contents with ripgrep",
      "schema": { "type": "object", "properties": { ... } }
    }
  ]
}
```

### `POST /tools/call`

Request:

```json
{"name": "grep", "args": {"pattern": "chunking", "literal": true, "limit": 5}}
```

Success:

```json
{"result": { ... }}
```

Error (same envelope as other endpoints):

```json
{"ok": false, "code": "INVALID_ARGS", "message": "argument \"limit\" must be of type integer"}
```

Arguments set to `null` and keys a tool's schema does not list are ignored, so
optional fields may be sent empty. Integer limits that are zero or negative use
the tool's default.

## Tools

All tools are read-only and sandboxed to their repo's root.

### Index and search tools

| Tool | Purpose |
|------|---------|
| `search` | Semantic vector search (same as `GET /search`) |
| `get_chunk` | Full indexed chunk body for a `(repo, id)` hit |
| `find_symbol` | Case-insensitive symbol lookup in the chunk table |
| `file_outline` | Indexed chunks in a file with line ranges |
| `hybrid_search` | Fused vector and independent lexical candidates with bounded top-hit context |
| `search_graph` | Locate a known exact, case-sensitive code symbol and choose its repo/path before tracing |
| `trace_path` | Follow source relationships; calls `in` = callers, `out` = callees; depth 1 = direct relationships. `max_depth` defaults to 2 and is capped at 16. |
| `detect_changes` | Git diff → hunk-overlapping symbols → 1–2 hop blast radius (direct / transitive); sets `fallback` when the requested range fails |
| `get_architecture` | Repo overview: size, FILE-node language mix, CALLS degree hubs, entrypoints |
| `find_references` | Graph usages plus additional word-boundary grep evidence; bounded and partial |

`hybrid_search` fetches up to `2×k` vector chunks and searches file contents
independently with bounded per-file matches. It fuses reciprocal ranks, merges
lexical lines inside vector chunks, favors files supported by both sources,
and diversifies the top `k` across files. The top three hits carry at most
6,000 characters of combined `context` with line ranges; `match_line` is the
best-ranked exact-text line in the hit, and truncated context stays centred on
it. The vector and lexical halves run concurrently. Lexical-only hits use
`id: 0`; use `read_file` for more context (not `get_chunk`). `repo` and
`path_glob` scope both branches; `kind` filters indexed lexical lines;
`min_score` filters the vector branch only. When vectors are unavailable,
lexical results can still be returned.

With `CBERG_GRAPH=false`, graph-only tools return HTTP 501 and `find_references` uses lexical matches.

`find_references` returns `{source, graph?, matches?, partial, limit_reached,
graph_error?, lexical_error?}`. It queries graph and word-boundary `rg` evidence
even when the graph has hits. `source` is `graph`, `grep`, or `graph+grep`.
Lexical hits sharing a graph edge's source path and line are removed; graph
edges have priority within one combined `limit` (default 50, maximum 200).
`path_prefix` restricts graph target lookup; `path_glob` restricts lexical lookup.
`partial` is always true. `limit_reached` reports source saturation or dropped
combined evidence, not an exact count of omitted usages. A source failure is
reported alongside usable evidence; if neither source is usable, the tool fails.
Lexical matches may include declarations/comments. Graph edges include
`resolution` and heuristic `confidence`; neither source proves complete coverage.

For a caller question, locate the definition with `search_graph`, then call
`trace_path` with its exact `name`, `repo`, and relative file `path_prefix`,
`direction: "in"`, `edge_kind: "calls"`, and `max_depth: 1`. `repo`/`path_prefix`
filter the starting definition, not later hops. Defaults are both directions and
depth 2. Use a file node and `edge_kind: "imports"` for file dependencies; a
type and `"contains"` for members. Same-name methods can remain ambiguous even
within a file, so inspect source instead of treating confidence as a probability.
Use `find_references` for broader symbol usage and `find_symbol`/`get_chunk` for
indexed bodies. The graph describes parsed source, not verified runtime or
HTTP/RPC relationships. `detect_changes` labels graph proximity, while
`get_architecture` entrypoints are name-based candidates.

With several configured roots, omitted `repo` searches all of them. A supplied
`repo` scopes graph target lookup and lexical search; incoming graph callers may
still come from another root. Graph edges/hops include `src_repo`/`dst_repo` and
process-local IDs. Re-query a symbol after reindexing to get its current ID.

`find_symbol`, `file_outline`, `get_chunk`, `search_graph`, and `trace_path` work in
**chunk-only mode** (without ONNX / vector indexing). Without an embedding model,
`search` and `hybrid_search` are omitted from the tool registry. In embedding-enabled
mode, `hybrid_search` can use its lexical branch while vectors are unavailable
during indexing.

### File and repo tools

| Tool | Purpose |
|------|---------|
| `repos` | List served repositories (key + root) |
| `grep` | Regex or literal search over files |
| `glob` | Find files by pattern |
| `read_file` | Read file content or a line range |
| `list_dir` | List one directory |
| `tree` | Directory tree (skips `.git`, `node_modules`, `vendor`, etc.) |
| `head` / `tail` / `wc` | Quick file inspection |
| `sed` | Read-only sed script via stdin |
| `pipe` | Read-only pipeline (see below) |
| `git_log` / `git_blame` | Git history and per-line authorship |

`repos` lists the served repositories. Other tools take an optional `repo` key:
with a single served repo it defaults to that repo; with several roots (`--root a,b` or a multi-repository project)
the key is required and an invalid value returns the available keys in the error.

When one served root lies inside another (a project directory and the
repositories under it), `glob` skips the inner root and `tree` lists it without descending.
For `grep`, `hybrid_search`, and `find_references`, omit `repo` to search all roots
or select a root to include it and its descendants. Each file belongs to the
innermost root. Paths and path globs are relative to that owner.
`read_file` and `list_dir` still accept paths through the outer root.

Structural tools are an exception: `search_graph`, `find_references`, hubs, and
architecture inspect all configured roots when `repo` is omitted. `trace_path`
can follow import-backed links across roots, but an ambiguous starting name
spanning several repos requires `repo`. Separately selected browser projects
remain isolated; only roots configured together share this query view.

### `pipe` — read-only pipelines

Runs a chained pipeline over the repo in one call:

```json
{"name":"pipe","args":{"command":"rg -l 'func main' --glob '*.go' | head -20"}}
```

Returns `{"command", "stdout", "truncated", "exit_codes"}`. **No shell is invoked** —
the command is tokenized (quote-aware), split on `|`, and each stage is exec'd
directly with `Dir` set to the repo root. Therefore:

- **Allowed commands:** `rg`, `grep`, `head`, `tail`, `wc`, `sort`, `uniq`, `cut`,
  `tr`, `nl`, `cat`, `paste`, `sed` (read-only script, as the `sed` tool). `awk` and
  `xargs` are excluded (they can execute arbitrary commands).
- **Rejected (400):** redirection/substitution/sequencing (`>`, `<`, `;`, `&`, `$()`,
  backticks), write/exec flags (`rg --pre`, `sort -o`, `sed -i`), and any command not
  on the allowlist.
- **Rejected (403):** absolute paths or `..` traversal in file operands and search globs.
- Only the first stage accepts files. Later stages read standard input. The
  [option list](../src/workspace/pipeline/filters.rs) covers short flag groups,
  exact long options and repeated expressions. The host utilities determine
  platform-specific formatting.
- Output is capped at 256 KiB per stage. The pipeline times out after 15 seconds.
  A stage exiting nonzero
  (e.g. `rg` finding nothing) is reported in `exit_codes`, not an error.

### Workspace limits

| Tool / area | Limit |
|-------------|-------|
| `grep` | 200 matches (default) |
| `glob` | 500 files |
| `read_file` | 64 KiB returned content (`truncated: true` when the cap cut it short). The reader scans the file to count lines and checks for disconnects between 64 KiB reads. |
| `git_log` | 20–200 entries |
| `git_blame` | 128 KiB output |
| `sed` | 64 KiB output |
| `tree` | depth 3, 2000 entries; skips `.git`, `node_modules`, etc. |
| `pipe` | 256 KiB stdout, 15 s timeout |

## Agent integration

The native Rust agent runtime (`codeberg-agent`) bridges daemon tools in process
via `build_codebase_tools` / `build_codebase_tools_from_catalog` against a
`CodeSearchBackend`, and **hides** the raw daemon `search` tool because the
built-in `search_code` tool wraps `hybrid_search` or `search` (falling back to
lexical search when embeddings are unavailable) with a compact result shape,
bounded top-hit chunk expansion, and evidence capture. All other advertised
daemon tools are wrapped automatically alongside `search_code`, `batch_lookup`,
`repo_map` (when `repos` is advertised), and optional `search_bundle`. No
readiness wait is needed to choose the tool list.

### Optional search expansion

`GET /search?expand=1&q=...` keeps the ordered results unchanged and adds
`expansions`, keyed by zero-based result position. Each entry contains
`body` and `truncated`. Up to three hits share 6,000 UTF-16 units with
2,500 per hit, rounded down at scalar boundaries. An empty map means no
bodies were available. A missing map signals a legacy server.

### Lookup batches

`GET /tools` advertises an optional `batch` array of read-only tool names.
`POST /tools/batch` accepts `{"calls":[{"name":"get_chunk","args":{"id":1}}]}`
with one to eight entries. The ordered `results` array contains a `result` or
a per-entry `status`, `code` and `message`. Identical requests share a result.
The client groups advertised lookups dispatched in the same event loop turn.
Within a model batch, each lookup retains its own deadline. Expired entries
are omitted before dispatch. In flight, a cancellation rejects that caller
and the client aborts the shared fetch once all callers cancel. Separate
model batches stay isolated. Outside a model batch, lookups must share an
abort signal to group. The client never automatically retries a failed batch.

### Local output budgets

Only the read-only tools in the optional `spill` catalogue accept a
`budget` alongside `name` and `args` on `/tools/call`. A local caller
creates a private directory under `CODEBERG_HOME/.transfers` using a
random 32-hex-digit `ticket` and supplies it with a UTF-16 `limit`. No
caller paths are accepted. The daemon exclusively creates and syncs
`body` there. Oversized responses carry `spill` with SHA-256 digest,
character and byte lengths, head, tail, optional array count and grep
evidence. Missing tickets, incompatible homes and write failures retain
the standard result. The agent publishes the body into its own context
store before returning a preview and removes the transfer directory.

## Browser model setup

`GET /api/setup` reports readiness even before project selection. A setup
failure returns HTTP 200 with `ready: false`, a reason, detail and provider
requirements. Missing credentials list environment variable names only.
Malformed YAML reports a parser code and location. Malformed saved JSON
reports a repair instruction, even if a second provider lacks credentials.

`GET /api/models` works even when zero projects are configured. It returns
available models and resolved selections, HTTP 503 when no providers in
`models.yml` are available with the current credentials, or HTTP 400 on
invalid configuration or malformed `model-settings.json` (without parser
excerpts). Unknown saved fields stay on disk. Model updates are validated and
written directly in Rust via `PUT /api/models`.

## Paired launcher controls

When started with `--web-standalone-v1 PORT --paired-controls-v1`, the daemon
consumes a single version 1 JSON object on stdin (at most 256 bytes, closed
within five seconds) containing `search` and `update` entries — each with
version 1, a distinct nonzero loopback port, and a distinct 64-character
lowercase hex token. Both response filters reject replies containing either
control token or loopback origin.

- `GET/PUT /api/settings/tools` — reads or updates `tool-settings.json` and forwards managed search operations over the authenticated search control bridge.
- `GET /api/update`, `POST /api/update/check`, `POST /api/update/restart` — enforces same-origin checks, JSON content types, and the 4 KiB restart payload limit before dispatching to the update control bridge.

Without `--paired-controls-v1`, update routes return HTTP 200 with
`"state": "unsupported"` and instructions to launch Codeberg via the `codeberg`
CLI for in-app updates.
