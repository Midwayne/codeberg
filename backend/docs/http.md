# HTTP API (`codeberg-d`)

Project-aware endpoints and compatibility behavior are described in [Projects](../../agent/web-ui/src/docs/content/projects.md).


The loopback Rust server indexes, searches and executes tools in process.

The daemon restores the project catalog; each active project serves one or more
repos through internal `CODEBERG_ROOTS` records. With no projects it stays idle.
Each repo has a stable key; search results and grep/glob hits
carry it, and tools accept it as `repo`.

## Optional browser listener

On Unix, `--capabilities` reports `web_socket: 1`. The internal launcher
argument `--web-socket-v1 PATH PORT` reserves a separate browser listener
on `127.0.0.1`. Without it the daemon only serves the search API below.
The browser port accepts the loopback address or localhost with its port.
The socket must be in an owner-only directory and match the agent bundle.

With a nonempty `CODEBERG_WEB_ROOT`, the browser listener serves public
GET requests outside `/api/` from that UI directory. Only point it at
public build files. It rejects parent traversal and symlinks below the root.
Existing files are immutable for one year. SPA navigation falls back to a
revalidated index, except missing files under `/assets/` return 404.
`/canvas` retains its restrictive content security policy. If no index exists,
Node supplies the embedded chat page.

The browser listener forwards remaining HTTP requests once to that Unix
socket. It preserves the browser Host, Origin, project selection, cursor
and response status. Node applies its route-specific authorization and
origin checks. Streaming bodies flow in both directions. A disconnected
browser closes the private connection. Use the existing run ID to reconnect.

When a reconnect identifies a run whose journal and initial chat snapshot
are being saved, status and stream reads wait for those writes. A discarded
admission returns 404 for status and 204 for the stream. On success, both
readers use the admitted run ID and the stream honors the requested cursor.
If Stop arrives during those initial saves, the run records its user abort
without calling the model and replays that abort to the original stream,
reconnects and retries; if a save fails after Stop by request ID, status
returns 404 and later retries of that request ID return 409.

An invalid host, tunnel or unsupported connection option returns HTTP 400
with code `invalid_web_request`. A missing private service or failure before
response headers returns HTTP 503 with code `web_unavailable`. Both errors
include a `message`. Verify the run or saved record before retrying a write.
A broken response after headers ends the stream. The daemon never resubmits
the request. See the [contract replay](agent-worker.md#replay-the-migration-contract).

### Standalone browser listener

On Unix, `--capabilities` also advertises `"web_standalone": 1`. The internal
launcher flag `--web-standalone-v1 PORT [--paired-controls-v1]` binds
`127.0.0.1:PORT` directly as the browser listener with no private `web.sock`
and no eager Node web server. The existing `--web-socket-v1 PATH PORT` proxy
mode remains unchanged for `CODEBERG_WEB_RUNTIME=rust`.

On Unix, `standalone` is the default mode (the launcher also normalizes
`daemon` and `lazy` to `standalone`; Windows keeps `node` as the default, and
Unix users can roll back with `CODEBERG_WEB_RUNTIME=node`). Before taking ports,
the launcher checks that `codeberg-d --capabilities` reports `"web_standalone": 1`
and that `agent/dist/web.protocol.json` reports `"execution": 1` with a matching
`"executionSha256"` digest for `agent/dist/execution.js`.

When `--paired-controls-v1` is passed, the daemon reads the version 1 paired
`search` and `update` control handoff JSON over stdin (two distinct nonzero
loopback ports and 64-character lowercase hex tokens, at most 256 bytes,
closed within five seconds) and serves `/api/settings/tools` and
`/api/update/*` directly in Rust without placing control URLs or tokens in the
environment or browser replies.

Standalone daemon configuration comes from the launcher environment:

- `CODEBERG_WEB_ROOT` — public UI build directory for `/`, `/docs`, and `/canvas`.
- `CODEBERG_NODE_BIN` — Node executable used only when spawning the execution worker (default `node`).
- `CODEBERG_EXECUTION_SCRIPT` — path to `agent/dist/execution.js`.
- `CODEBERG_EXECUTION_IDLE_MS` — idle timeout in milliseconds before the daemon drains and reclaims an idle execution worker (standalone default `300000`; `0` disables idle exit).
- `CODEBERG_DAEMON_URL` — loopback daemon URL passed to the worker (default `http://127.0.0.1:<CODEBERG_HTTP_PORT>`).
- `CODEBERG_DEMO_AGENT` / `CODEBERG_DEMO_DELAY_MS` — optional scripted demo mode.
- Agent settings and provider API keys (`CODEBERG_MODEL`, `CODEBERG_WEB_USE`, `CODEBERG_LEARNING_USE`, `CODEBERG_SEARXNG_URL`, `CODEBERG_MCP_*`, `CODEBERG_DBMCP_*`, `CODEBERG_SCRIPT_*`, and configured provider keys) are forwarded only into the supervised execution child environment and never exposed in HTTP responses or logs.

Ownership in standalone mode splits cleanly between local state in Rust and
on-demand model execution in Node:

| Area | Owner | Routes / operations |
|------|-------|---------------------|
| UI, docs, and canvas shell | Rust daemon (zero Node) | `GET /`, `/docs`, `/canvas`, static assets (symlink/traversal checks and `/canvas` CSP preserved) |
| Projects and health | Rust daemon (zero Node) | `GET/POST /api/projects`, `PATCH/DELETE /api/projects/:id`, `POST /api/projects/pick-directory`, `POST /api/config/open-directory`, `GET /api/project/status`, `POST /api/project/retry` |
| Setup, models, commands, citations | Rust daemon (zero Node) | `GET /api/setup`, `GET/PUT /api/models`, `GET /api/commands`, `GET /api/meta`, `GET /api/source` |
| Saved chats and chat search | Rust daemon (zero Node) | `GET/PUT/PATCH/DELETE /api/sessions*` (JSON and SQLite), message pins, `GET /api/chat-search` |
| Active runs, journals, SSE | Rust daemon (zero Node for reads/stop) | `POST /api/chat` admission/stream framing, `GET /api/chat/:chatId/run`, `GET /api/chat/:chatId/stream?after=`, `POST /api/chat/:chatId/stop`, recovery and persistence |
| Schedules and background queues | Rust daemon (zero Node until due) | `GET/POST /api/schedules`, `DELETE /api/schedules/:id`, bounded startup discovery; starts tick loops only for projects with pending work and wakes the execution worker lazily when due |
| Local views and settings | Rust daemon (zero Node) | `GET /api/extensions`, skill preview, `GET/PUT /api/canvas/*`, `/api/settings/canvas`, `GET/PUT /api/settings/themes`, `GET /api/settings/usage`, `GET /api/settings/resources`, `POST /api/settings/cleanup`, read-only Knowledge and Learning views under `GET /api/learning*` |
| Paired launcher controls | Rust daemon (`--paired-controls-v1`) | `GET/PUT /api/settings/tools`, `GET /api/update`, `POST /api/update/check`, `POST /api/update/restart` |
| Model execution and generation | On-demand Node worker (`agent/dist/execution.js`) | Provider SDK turns for `POST /api/chat` and due scheduled runs, tool/subagent loops, `POST /api/themes/generate`, and auxiliary `title`/`generate` tasks |

Standalone routes preserve loopback `Host` checks, `Origin` same-origin checks
on mutations, `Cache-Control: no-store`, JSON `Content-Type` validation,
`X-Codeberg-Project` selection (defaulting to catalog `defaultId`, 404 on
unknown project, 400 on duplicate header, 409 during project deletion), and
the SSE UI Message Stream v1 headers (`content-type: text/event-stream`,
`cache-control: no-cache`, `x-vercel-ai-ui-message-stream: v1`,
`x-accel-buffering: no`, `x-codeberg-run`, `x-codeberg-status`). On `SIGTERM`
or `SIGINT`, the daemon closes active schedulers and runs and drains any live
execution worker cleanly before exiting.

To roll back, stop Codeberg, set `CODEBERG_WEB_RUNTIME=node`,
and start Codeberg again. JSON and SQLite chat stores and run journals remain
compatible across `node`, `rust`, and `standalone` runtimes. See the
[on-demand execution worker](agent-worker.md#on-demand-execution-worker) for
the stdio wire protocol, idle reclamation, and packaged standalone replay.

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
The web proxy preserves it so the UI can hide routine indexing notices when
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

Resource monitoring details: [Storage and resources](../../agent/web-ui/src/docs/content/storage.md). Resource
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

The TypeScript agent bridges daemon tools via `daemonToolSource`, but **hides**
the daemon `search` tool because the built-in `search_code` tool already wraps
`GET /search` with a compact result shape and evidence-ledger capture. All
other advertised daemon tools are available to the model automatically. When the
daemon omits `search`, the agent omits `search_code` and `search_bundle` and uses
lexical search guidance. No readiness wait is needed to choose the tool list.

See [agent/README.md](../../agent/README.md) for the recommended search workflow.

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

## Local browser projects

A daemon advertising `web_projects: 1` accepts the additional
`--local-projects-v1` option after the private socket and browser port.
Use it only with the [matching agent](agent-worker.md#private-project-generation)
and the local project service.

The browser's `GET /api/projects` reads the same registry as `GET /projects`.
Only the browser response adds `catalogPath` and each project's
`configDirectory`. It uses `Cache-Control: no-store`. When the registry lock
is occupied the agent handles the request with its existing bounded read
and last-known catalog fallback. The search API never delegates to the
private web service.

The daemon replaces any incoming `x-codeberg-catalog-generation` header.
The generation advances after saving a catalog, including a restored
catalog following a failed deletion. It is scoped to this daemon process.
The agent retains migration, scheduled work, admission and write ownership.

With local projects enabled, `GET /api/project/status` resolves
`X-Codeberg-Project` against the registry and defaults only when the
header is absent. It uses the selected project's existing health route.
An unknown project returns 404, an offline directory returns 503, and a
15-second timeout returns 504. Browser errors remain plain text. During
an active browser deletion, status requests go through Node's deletion
checks. Project mutations and retries still go through the agent.

### Built-in command catalog

The Unix capability `web_commands: 1` permits `--command-catalog-v1 SHA256`
after `--local-projects-v1`. The shipped launcher leaves it off. Use the
[isolated reader](../../scripts/perf/runtime_command_reader.py) with a
matching agent build. Never enable it for custom command overrides.

Verify the agent bundle against `sha256` in `web.protocol.json`, copy
`web.commands.json` to `commands-v1.json` in the private socket directory
and supply the manifest's `commandsSha256` as 64 lowercase hex digits.
The daemon reads a regular file of at most 1 MiB once at startup. An
invalid digest argument prevents startup. Missing, linked, mismatched
or invalid catalogs leave the route with Node.

For a known selected or default project, `GET /api/commands` returns
the uncached built-in list without opening a project handler. Unknown
or unavailable selections, active deletions and other methods fall
back to Node. The search API has no such route. Omit the option and
digest on restart to restore agent handling.

### Private citation reader

On Unix, `web_source_reader: 1` advertises the optional daemon flag
`--source-reader-v1` after `--local-projects-v1`. The launcher does
not request this flag. Use it only for isolated integration checks with
the matching agent.

With the flag, the browser listener can answer `GET /api/source` for a
single explicit `X-Codeberg-Project` and a nonempty `path`. The optional
positive integer `line` defaults to 1. Successful reads return the same
uncached JSON file window and alternate root names as the agent. They
use the selected project's current roots without starting its index.
A registry lookup that exceeds 15 seconds ends with 504.

Node still handles default or ambiguous selection, active browser deletions,
unsupported input, registry contention, missing files, special files and
lookup errors. Keep the private agent available. A delegated lookup can
perform additional file work. The search listener has no browser source
route. Restart without the flag to return all source requests to Node.

## Private Tools owner

The Unix daemon advertises `web_tools_owner: 1`. The
[isolated daemon](../../scripts/perf/runtime_tools_listener.py) and
[paired agent](../../scripts/perf/runtime_tools_stack.py) replays
select this mode. The shipped launcher keeps the agent as the Tools
owner. Do not run a local agent writer against a delegated home.

Append `--tools-owner-v1` to both children after the local projects,
model catalog and model writer options. The agent binds the cancellation
socket before restoring settings and waits for restoration before
accepting requests. An unavailable owner never triggers a local write.
Turn preparation disables optional tools when the owner cannot reply.
This mode consumes stdin, so it cannot be combined
with the separate `--update-status-v1` handoff. Send a JSON object with
`search` and `update` entries, each with version 1, a distinct nonzero
loopback port and a distinct 64-character lowercase hexadecimal token.
Close stdin within five seconds. The whole document must fit in 256 bytes.
Both credentials are needed to exclude control values from search replies.
The Tools owner only contacts the search bridge.

The owner accepts `POST /tools` on `t.sock` in the private web directory.
Use JSON with an `action` of `current`, `restore`, `update` or `environment`.
Only updates take a nested `change` object. Only turn preparation
(`environment`) returns private process values. There is no corresponding
public route. The agent must handle empty `POST /cancel` requests on
`c.sock` and return 204 after browser cleanup. An unconfirmed cleanup
returns 503 with code `browser_cleanup_unconfirmed` and leaves the saved
switch off. Stop both processes before returning to the local writer.

### Optional browser Tools reads

The daemon capability `web_tools_reader: 1` allows a separate
`--tools-reader-v1` argument after `--tools-owner-v1` on the daemon
only. The [isolated reader replay](../../scripts/perf/runtime_tools_reader.py)
uses this option. The shipped launcher leaves both options off.

With the reader enabled, `GET /api/settings/tools` can run without Node
on the browser port. It waits for previously admitted changes on the
same owner. The response is uncached and contains only public settings.
Foreign origins receive 403. The browser error body keeps the existing
`error` field. Other methods still require the agent. The search API
does not expose this route. Remove the reader option to proxy reads
through the agent while keeping delegated settings ownership.

### Optional browser Tools changes

A Unix daemon with `web_tools_mutations: 1` accepts
`--tools-mutations-v1` after the owner and reader options. The
[paired mutation replay](../../scripts/perf/runtime_tools_mutations.py)
uses this option. The shipped launcher leaves it off.

Only `PUT /api/settings/tools` moves to the same owner as the direct
GET. It preserves the browser origin check, JSON requirement, 4 KiB
limit, partial-update rules and uncached browser error format. Other
methods still pass to the agent. A save that leaves Browser Use off
still needs the agent to confirm cleanup. A 503 after saving can mean
the switch is off but cleanup could not be confirmed. Reload settings
and restart Codeberg to stop remaining tasks. Do not retry the request
through a second writer.

### Optional paired updates

The Unix capability `web_paired_updates: 1` permits the daemon option
`--paired-updates-v1` after `--tools-mutations-v1`. This selects update
status from the same private Tools handoff. Do not send another stdin
payload or combine it with `--update-status-v1`. Both response filters
reject messages containing either control token or either loopback origin.

Add `--update-check-v1` and then `--update-restart-v1` to opt into those
actions in order. Unselected actions still require the agent. To return
all update routes to Node, omit all three update options and restore the
agent's update control configuration. The shipped launcher leaves this
mode off. Test with the [paired replay](../../scripts/perf/runtime_paired_updates.py)
and disposable controls only.

## Browser update status

On Unix, `web_update_status: 1` in `--capabilities` permits a private
launcher to pass `--update-status-v1` after `--local-projects-v1`.
The shipped launcher does not select this flag. Only use it with the
[disposable bridge replay](../../scripts/perf/runtime_update_listener.py).

The launcher sends one version 1 JSON object over stdin, with a nonzero
loopback port and the update bridge token, then closes the pipe.
The daemon rejects unknown fields, more than 256 bytes or a handoff that
does not finish in five seconds. A failed handoff prevents startup.

With this flag the browser listener owns `GET /api/update`. It accepts
requests without an Origin or with the same HTTP or HTTPS host and port.
It rejects other origins with 403 and other methods with 405. Each valid
request sends one authenticated GET to the launcher's IPv4 loopback
bridge. Responses are uncached. A timeout after five seconds, redirect,
invalid response or body larger than 64 KiB returns 503. The search
listener has no update route.

With only this flag, checks and restarts still require the private agent.
Omit the flag and stdin payload to proxy status to Node again.

### Optional browser update checks

On Unix, `web_update_check: 1` permits adding `--update-check-v1` after
`--update-status-v1`. The shipped launcher never selects it. Use only
with the [isolated check replay](../../scripts/perf/runtime_update_check.py).
A real launcher may download a release when asked to check.

`POST /api/update/check` requires the same origin rules and an
`application/json` content type. Other methods return 405 and other
media types return 415. As in the agent, the body is ignored. A permitted
request sends one empty authenticated POST to the fixed `/check` path.
It uses the status response filter and limits, including a sanitized
409 for a refusal. The daemon never retries or falls back after dispatch.
Omit the check flag to return checks to Node. With only status and
check selected, restart stays proxied.

### Browser restart requests

The agent handles `POST /api/update/restart` with the same origin and
JSON media checks as update checks. Send the displayed release in
`{"version":"v1.2.3"}`. Legacy empty bodies and empty objects request the
currently ready release. A malformed selection returns 400 and requests
over 4096 bytes return 413 before launcher dispatch. A stale version
returns 409. Refresh the update status before retrying. A 202 response
means the launcher accepted the request.

On Unix, `web_update_restart: 1` permits the additional
`--update-restart-v1` flag after `--update-check-v1`. The browser
listener then validates the request and sends a single authenticated
POST to the private `/restart` control. Only the selected version is
forwarded. Replies use the same filters as update status. The daemon
does not retry or fall back on failure. A lost reply does not prove
that a restart was rejected. Check the current release before retrying.

The shipped launcher does not enable this option. Use only with the
[synthetic restart replay](../../scripts/perf/runtime_update_restart.py).
Omit the restart flag to restore agent handling on the next launch.

## Browser model setup

`GET /api/setup` reports readiness even before project selection. A setup
failure returns HTTP 200 with `ready: false`, a reason, detail and provider
requirements. Missing credentials list environment variable names only.
Malformed YAML reports a parser code and location. Malformed saved JSON
reports a repair instruction, even if a second provider lacks credentials.

`GET /api/models` follows project admission. It returns available models and
resolved selections, or HTTP 500 on configuration failure. Neither error
should include parser excerpts. Unknown saved fields stay on disk.

Run `python -m scripts.perf.runtime_setup "$LAUNCHER" --root "$RELEASE_ROOT"`
on a built Unix stack. The replay compares direct and Rust-fronted responses
for absent and malformed catalogs, missing credentials, malformed choices
and repaired choices. It uses disposable homes, a synthetic marker and
read requests only. No provider calls are needed.

### Empty setup in the Rust listener

A Unix daemon with `web_empty_setup: 1` accepts `--empty-setup-v1` after
`--local-projects-v1`. Supply this only when the agent has no default
model and shares the daemon home. Rust answers `GET /api/setup` with the
same no-model response when both configuration files are absent. Each
request checks both paths. An existing entry, including a broken symlink,
or an uncertain metadata result delegates to Node. Model reads and all
writes continue through Node. Omit the option to restore forwarding.

With a disposable launcher wrapper adding the flag only to the web daemon
command, the five-state replay passed. An empty home returned the same
setup JSON while its private Node process was suspended. The parent timed
out at two seconds under the same pause. This is an ownership check.

The launcher selects this flag only in Rust web mode with local project
negotiation, a version 1 empty-setup capability and no model override.
An older daemon or external project service keeps setup on Node.

### Configured browser reads

On Unix, `web_catalog: 1` advertises the optional `--model-catalog-v1`
daemon flag after `--local-projects-v1`. The option uses the agent's
[private defaults](agent-worker.md#private-model-defaults). No search
route exposes the defaults, settings or configuration files.

For each GET the listener checks the YAML bytes against the private
source digest and reads the current saved choices. With a valid snapshot
it answers setup before project selection. Model reads also require
a known project and no active deletion. A missing snapshot, changed
source, malformed saved JSON, symlink, nonregular file, input over 1 MiB,
or uncertain project selection delegates to Node. A YAML change can
therefore take effect without a restart. Node validates all model updates.

With matching local components, the launcher supplies the same ordered
project, catalog and writer flags to the private agent and daemon. A
missing or incompatible writer capability leaves the agent as the sole
writer. The agent still validates the browser request before handing
the prepared document to the [private writer](agent-worker.md#private-model-commits).
A conflict or an uncertain response requires reloading the settings.
