# Local agent worker

The agent can start the matching Rust binary over private stdin/stdout
pipes for operations on local user data. This avoids exposing chat storage,
journals or context paths through the project HTTP API. The index daemon
continues to serve search, tool calls and read-only lookup batches over HTTP.

## Enable or disable

The launcher supplies the absolute path of the same `codeberg-d` binary
it started. Set `CODEBERG_AGENT_WORKER=off` before launching to opt out.
When running Node directly, set `CODEBERG_AGENT_WORKER` to the absolute
path of the matching, trusted binary.
The agent checks for `agent_worker: 1` in `--capabilities`. Concurrent requests
share one probe per executable path. A failed probe rejects those requests.
The next request checks again. Successful checks stay cached for the agent
process lifetime. The agent never automatically replays a worker operation.
Keep the binary and agent on the same version. The worker reads newline-delimited
JSON requests under `--agent-worker` without starting a server, indexing a
project, loading embeddings or binding a socket. Each request receives one
`value` or `error` reply in order. An idle connection closes after a second.

Setting the binary enables the local context, history, journal, bulk dataset
and daemon output transfer paths. SQLite is a separate storage choice.
For direct Node use, unset the variable to disable acceleration **after exporting
any converted sessions**. Search expansion and batches use HTTP capability
detection and work independently.

## Boundaries and recovery

| Operation | State held by Rust | Recovery |
|---|---|---|
| Context | A bounded file scan under the worker's current directory | The agent still resolves allowed roots and determines traversal order. Extra skill roots, unsupported regex syntax, long lines and worker errors use the existing TS path. Cancellation stops the scan. |
| History | Prefix hashes, cumulative estimates and user exchange boundaries | Only changed suffixes and numeric estimates cross the pipe. On a prefix miss, resend the accounting rows. Explicit keep counts, short histories and restored summaries keep the existing selection path. |
| Sessions | One SQLite connection per active store, WAL, revisions and trigram index | Each transaction checks its base revision. Stale writes fail. After an uncertain commit, reload the chat. Never write a JSON fallback into a SQLite store. |
| Tool results | One use of a caller-created transfer directory | The daemon syncs the payload before returning a preview. The agent links it into the context store. Missing local capability keeps ordinary inline results. |
| Run journal | Immutable output files under the run's `.outputs` | Completed tool events of at least 64 KiB use a digest. The payload is synced before the existing group commit. Replay verifies hashes. The 32 MiB cap still counts reconstructed events. Run deletion removes its payloads. |
| Dataset | One page of at most 128 files and 8 MiB | The agent preserves directory ordering, JSON numeric semantics and revision filtering. Incomplete, unreadable or oversized pages fall back to individual reads. |

Keep a chat's context and run files with its backup. Shared context files
and run-local output files have different lifetimes. A crash between file
publication and journal sync can leave an unreferenced file inside the run.
The worker never follows a journal reference into another run. In-flight
operations must finish before an offline conversion. Older clients cannot
hydrate journal references. The offline JSON export inlines those references
in the destination, even when the original store is JSON. Do not resume an
active run in an older client.

## Session cutover

See the [storage guide](../../agent/web-ui/src/docs/content/storage.md)
for conversion and export. The command requires a new directory, checks
source blobs, verifies each round trip and copies ancillary files. A failed
copy leaves the source authoritative. Retry into another fresh directory.
Keep old clients stopped throughout migration and after cutover. A mixed
JSON and SQLite directory is rejected on open.

The existing browser endpoints keep returning complete conversations by
default. For bounded reads, `GET /api/sessions/{id}?offset=0&limit=100`
returns the metadata and the requested slice of messages in order, capped
at 400. A page is read-only and must never be sent as a full replacement.
Session writes still receive the browser's complete message array. Only
changed message payloads are sent to SQLite. Search indexes the title and
visible user/assistant text folded in the agent's locale. Long substring
queries use FTS5 trigram candidates with exact matching. Short strings use
SQLite substring scanning. TS retains final snippet formatting and pin scope.

## Verification

Run from the repository root with both npm dependency trees installed.

```sh
cargo build --release --locked --all-features
make check
make agent-check
python3 scripts/perf/agent.py
export CODEBERG_AGENT_WORKER="$PWD/target/release/codeberg-d"
cd agent
npx vitest run local-worker.test sessions/native.test sessions/copy.test history-native history-storage context/ native-batch native-search journal-batch
AGENT_REPLAY=1 npx vitest run replay-local replay-context history-native replay.test --maxWorkers=1 --reporter verbose
AGENT_MATRIX=1 npx vitest run replay-matrix --reporter verbose
```

The Python replay creates a temporary project, a separate home and synthetic
files. It starts the actual release daemon with the performance harness's
deterministic embedding worker and cleans up on exit. The legacy comparison
uses separate HTTP calls against the same index. Report transport times
separately from model latency. The local replays print five measured trials
after warm-up. Run them without competing builds.

On Linux, measure timeout-wrapped model batches alongside interactive
searches with `python3 scripts/perf/agent.py --load /tmp/load.json` from
the repository root. Add `--journal` to include durable web tool events.
The two phases run against an idle index and during background indexing.
The script checks the index state and records the trial summaries, HTTP
counts, sampled Node and daemon RSS and observed GC events in JSON.

Run the local replay again with the worker variable unset to measure the
original context and dataset paths. The scale matrix creates a temporary
1 GB corpus, exercises 10,000 chats and removes its fixtures. Allow at least
2 GB of free scratch space. Run it outside the ordinary test suite.

## Replay the migration contract

From the source checkout with a built launcher, release daemon, agent and UI,
run the following on Linux. The replay uses temporary homes and the demo model.

```sh
python -m scripts.perf.runtime_contract /absolute/path/to/codeberg
```

The [browser fixtures](../../scripts/perf/runtime_contract.py) check status,
MIME type, cache policy, JSON and text responses, two projects sharing a chat
ID, missing runs, method and origin checks, cancellation and cursor replay.
The browser has no negotiated version. The stream uses
`x-vercel-ai-ui-message-stream: v1`. Only adjacent deltas of the same kind
are grouped for event order. Cursor replay compares every event, including IDs.
Dates, port numbers and transport framing may vary.

The [pipe fixtures](../../scripts/perf/runtime_protocol.py) require a Rust
binary reporting numeric `agent_worker: 1`. Either ONNX build is valid.
A missing or incompatible version cannot serve worker requests. Use JSON
with the worker off for legacy operation. A converted SQLite store needs
the compatible worker or an explicit export first. The replay checks ordered
success, stale revision rejection, unknown operation and recovery on one pipe.

## Startup and rollback replay

On Linux with Python and psutil, use the builds from the contract replay.

```sh
python -m scripts.perf.runtime_startup /absolute/path/to/codeberg
```

The [fixture](../../scripts/perf/runtime_startup.py) copies the launcher into a
temporary installation and links its agent payload. A shell adapter replaces
only the capability response and detects unexpected worker starts. The
search process still runs the real daemon. The older version is simulated.

| Scenario | Expected result |
|---|---|
| No bundled Node and empty PATH | Launcher exits with a Node installation error before browser handoff. |
| Worker off, JSON | The seeded chat opens. |
| Worker off, converted SQLite | Project access returns 503 with export guidance. |
| Worker version absent or probe exits unsuccessfully, converted SQLite | Project access returns 503 with repair guidance. Command output stays private. |

For each successful launch the test checks the daemon owns the search port
and Node owns the browser port. No case starts an incompatible worker or
creates JSON in the converted store. Stop all clients before changing versions.
Restore a matching binary to read SQLite, then export offline before opting out.

## Private project generation

The optional agent bundle field `projects: 1` advertises support for
`--web-socket-v1 PATH --local-projects-v1`. In this mode the local
registry attaches a decimal `x-codeberg-catalog-generation` to forwarded
requests. A browser-supplied value must be replaced by the proxy.
Direct mode ignores this header.

Generation zero represents the initial catalog. A newer generation requires
a fresh read from the project service before dispatching to a project.
Concurrent selections share the read. On failure the request fails closed
and a later request may try the read again. A catalog replaced by a concurrent
write must be reconciled too. At most two refresh waits are allowed per
request. No mutation is replayed.

### Private model defaults

The agent advertises `catalog: 1` in its digest-bound web manifest.
Only a private listener started with `--local-projects-v1 --model-catalog-v1`
publishes `models-v1.json` alongside its socket after listening. The launcher
must provide a fresh owner-only directory for every invocation. Publication
uses a mode 0600 immutable file. No public route serves it.

The document contains `source`, the SHA-256 hex digest of the exact
`models.yml` bytes or null when absent, and `defaults`, the browser model
response before applying saved selections. The agent filters providers
and validates YAML. The document excludes raw YAML, environment values
and saved choices. Invalid input or failed publication leaves the agent
serving requests normally. A consumer must check the source on each read
and delegate if it has changed. Restarting refreshes the private document.

### Private model commits

A Unix daemon advertising `web_model_writer: 1` accepts
`--model-writer-v1` after the model catalog option. It binds `m.sock`
in the same private directory. Only that listener serves
`PUT /model-settings`. The caller supplies the validated JSON object
as bytes and `X-Codeberg-Prior` as the previous file's SHA-256 hex
digest or `missing`. The only destination is the home settings file.

The daemon stages up to 1 MiB in the same directory, flushes the file,
checks the stored revision under its process lock, replaces the file
and syncs the directory. Two callers using the same prior revision and
different content cannot both replace it. The lock coordinates daemon
requests. External editors do not participate in this lock.

HTTP 204 confirms the commit. A stale or corrupt predecessor returns
409. A storage or connection failure can occur after replacement.
Reload before retrying and never automatically resubmit to either writer.

A release smoke test used a disposable home and no agent. The search
port returned 404 and the web port 503 without changing disk. The private
socket returned 204, published the submitted bytes and shut down cleanly.

The agent advertises `writer: 1` in its web manifest. With the writer
option after the catalog option, the agent still serializes validation,
merges disk-only extensions and refreshes learning evaluations after a
confirmed save. It sends one document to the private writer. The previous
revision comes from the original bytes used to resolve settings. A lost
acknowledgement or timeout returns a request to reload. The agent never
retries automatically or uses its own file writer in this mode.

## On-demand execution worker

In standalone mode (`CODEBERG_WEB_RUNTIME=standalone`, daemon flag
`--web-standalone-v1 PORT [--paired-controls-v1]`, capability
`"web_standalone": 1`), ownership reverses compared to `--agent-worker`:
`codeberg-d` owns the browser listener and all local state, and lazily starts
one supervised `node agent/dist/execution.js` child over private stdin/stdout
pipes only when a model turn or auxiliary generation task runs. See
[Standalone browser listener](http.md#standalone-browser-listener) for the
HTTP route boundary.

`agent/dist/execution.js` binds no HTTP port and no Unix socket. During build,
`agent/dist/web.protocol.json` records `"execution": 1` and
`"executionSha256"` so the launcher verifies the bundle matches before taking
ports. (The earlier R4-1 exploration notes remain in
[execution frames and replay](../../docs/benchmarks/daemon-runtime/R4-1/README.md#execution-frames).)

### Framed stdio protocol (`version: 1`)

Both directions carry one UTF-8 JSON object per line terminated by `\n`,
bounded at **1 MiB** (`1,048,576` bytes excluding LF). Every frame must carry
numeric `"version": 1`. Bad UTF-8, invalid JSON, unknown ops/types, oversized
frames, or incomplete final lines fail the frame reader. Child `stderr` is
discarded (`/dev/null`) so raw provider errors never leak.

Commands (`codeberg-d` → `execution.js`):

| `op` | Required fields | Purpose |
|------|-----------------|---------|
| `start` | `version`, `id`, and `messages` / `task` / `prompt` | Admit a turn with monotonic positive safe integer `id`. Production turns pass `projectId`, `chatId`, `runId`, `messages`, optional `selection`, `daemonUrl`, and `home`. Auxiliary tasks pass `task` (`kind: "title" \| "theme" \| "generate"`). Legacy demo tests pass `prompt`. |
| `cancel` | `version`, `id` | Abort only the matching in-flight turn without stopping the worker. |
| `shutdown` | `version` | Stop accepting new turns, drain in-flight turns, close pooled agents/browser sessions/logs, reply with `shutdown`, and exit. |

Replies (`execution.js` → `codeberg-d`):

| `type` | Fields | Meaning |
|--------|--------|---------|
| `ready` | `version` | Emitted once after worker startup completes (within the 10 s startup deadline). |
| `event` | `version`, `id`, `data` | One streamed `UIMessageChunk` for turn `id`. |
| `tool` | `version`, `id`, `data` | One `ToolObservation` emitted during tool execution. |
| `usage` | `version`, `id`, `data` | One `UsageMetric` token/cost record for usage accounting. |
| `rejected` | `version`, `id`, `code` | Start refused: `busy` (slots full), `stale_id` (non-monotonic ID), or `closed` (shutting down). |
| `end` | `version`, `id`, `status`, optional `error` | Terminal frame for turn `id`: `completed`, `cancelled`, or `failed`. Any `error` string is sanitized to strip secrets. |
| `shutdown` | `version` | Confirms graceful drain before process exit. |

### Supervisor lifecycle and idle reclamation

- **Lazy startup and shared readiness:** the supervisor starts `Cold` with no
  Node child. Local browsing, project management, saved chat reads/edits/search,
  settings, schedules, and daemon code search never spawn Node. Concurrent
  first callers share a single startup handshake (`Starting` → `Running`).
- **Environment isolation:** the child spawns with `env_clear()` and receives
  only `HOME`, `CODEBERG_HOME`, `CODEBERG_DAEMON_URL`,
  `CODEBERG_EXECUTION_MAX_CONCURRENCY` (default `4`, capped at `32`), optional
  demo flags, and explicitly forwarded agent/provider environment variables —
  never launcher control URLs or tokens. `kill_on_drop(true)` prevents orphan
  children.
- **Crash handling:** if the worker exits mid-turn, in-flight turns fail with
  `execution_worker_crashed` without silently replaying admitted requests.
  Subsequent turns may start a fresh worker up to the bounded restart cap
  (default `3`).
- **Idle reclamation (`CODEBERG_EXECUTION_IDLE_MS`):** once active turns drop
  to zero, the supervisor starts an epoch-guarded timer (standalone default
  `300000` ms / 5 minutes; `0` disables idle exit). On expiry it transitions
  `Running` → `Draining`, sends `op: "shutdown"` (5 s drain timeout with
  force-kill fallback), and returns to `Cold`. Any turn arriving during
  `Draining` waits for clean exit and transparently starts a fresh worker with
  a new PID without dropping or duplicating the turn.

### Standalone replay and rollback

On Linux with Python 3, `psutil`, and a built launcher, release daemon, agent,
and web UI, verify standalone mode end to end across both JSON and SQLite
stores:

```sh
python -m scripts.perf.runtime_standalone /absolute/path/to/codeberg
```

The [standalone replay](../../scripts/perf/runtime_standalone.py) configures
disposable homes with `CODEBERG_WEB_RUNTIME=standalone`,
`CODEBERG_EXECUTION_IDLE_MS=1500`, and `CODEBERG_DEMO_AGENT=1`, then checks:

1. **Zero-Node local journey:** `codeberg-d` owns both daemon and web ports
   and zero `node` descendants exist across `/`, `/docs`, projects, status,
   setup, meta, commands, sessions list/paging/search/PATCH edits, extensions,
   themes, usage, learning, schedules, and daemon `/tools/call` (`grep`).
2. **Lazy execution and warm reuse:** first `POST /api/chat` spawns one
   `execution.js` child under `codeberg-d`, streams valid SSE UI Message Stream
   v1 chunks with `x-codeberg-run` and `x-codeberg-status`, and persists the
   reply; a follow-up turn reuses the same PID; `POST /api/chat/:id/stop` and
   `GET /api/chat/:id/stream?after=` cursor replay both pass.
3. **Idle reclamation and recovery:** waiting past `CODEBERG_EXECUTION_IDLE_MS`
   reclaims the worker cleanly back to zero `node` processes, and a third turn
   starts a fresh `execution.js` PID on demand.
4. **Rollback parity:** switching the same home's `config` back to
   `CODEBERG_WEB_RUNTIME=node` and restarting confirms saved chats, titles,
   pins, archive flags, message history, and run cursors read identically.


## Private citation checks

For isolated tests, pass `--source-reader-v1` to a compatible Unix daemon
after `--local-projects-v1`. The switch applies only to the daemon. Keep
the agent running for delegated requests and deletion coordination.
The launcher leaves the switch off. See the
[HTTP contract](http.md#private-citation-reader) and the
[standalone and packaged checks](../../docs/benchmarks/daemon-runtime/R3-3/README.md#private-citation-listener).
