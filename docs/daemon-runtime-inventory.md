# R0-1 · Startup and runtime ownership

[Plan](daemon-runtime-plan.md) · [Synthetic trace and replay](benchmarks/daemon-runtime/R0-1/demo/README.md)

At `cf2409b0`, opening saved history requires Node. The first request for
**any handler route** can start recovery and timers, even a context lookup
for a blank chat. Listing chats itself needs no model. The daemon has a
separate initialization path. Go's health check can start the default index
before the browser opens.

## Opt-in listener audit

The tables below retain the R0 baseline. In the opt-in Unix stack,
[web dispatch](../backend/src/web/mod.rs) serves compiled assets and
eligible setup, catalog, project status and model reads. Missing context
or an active deletion can require Node fallback. The proxy preserves
project selection and origin headers and never retries a sent mutation.

The private [settings writer](../backend/src/web/writer.rs) accepts
PUT `/model-settings` on a separate Unix socket only. Node validates
the model choice. Rust checks the previous revision before committing
to the fixed destination. This route is outside the browser API.

The shipped launcher still sends Tools and update actions through
Node. The [private control protocol](../backend/docs/http.md#private-tools-owner)
is exercised only in disposable launches. The three settings sockets
are distinct from the browser proxy and the search API.

| Private operation | Caller → owner | Effect |
|---|---|---|
| PUT `/model-settings` on `m.sock` | Node → Rust | Commit a validated model selection against the expected revision |
| POST `/tools` on `t.sock` | Node → Rust | Serialize inspection, restoration, changes and private turn values with browser Tools operations |
| POST `/cancel` on `c.sock` | Rust → Node | Await browser cleanup after saving the off switch. A missing acknowledgement leaves the switch off and returns 503 |

The search listener's GET `/tools` lists available tools and has no
settings access. The experimental browser listener can read and change
`/api/settings/tools` through the same Rust owner. The paired update option
allows status and separately gated checks and restarts. Both clients use
one private stdin handoff and filter both origins and tokens. Go retains
worker supervision, downloads and restart decisions. Never retry a
dispatched mutation through the proxy.

The isolated [command reader](../backend/docs/http.md#built-in-command-catalog)
can serve the built-in command list for known projects. The shipped
launcher leaves command completion with Node.

Node still handles metadata, sessions, schedules,
source citations, extension discovery, canvas edits, knowledge and
learning. Startup restores managed search. Viewing Tools now checks its
status without configuring it.
A public Rust listener alone does not permit removing the proxy or
starting Node lazily.

## Launch through shutdown

H is the configured Codeberg home, P its `projects/<id>` directory and S
the project's `web-sessions` directory. Processes run as the local user.
The permissions below describe required access, not OS isolation. The last
column proposes ownership after migration. Overlapping work can finish in
a different order.

| Caller → current owner | Operation, state and authority | Destination |
|---|---|---|
| Terminal → [Go cmdRun](../launcher/cmd/codeberg/run.go) | Parse flags, config and environment including keys. Write missing starter files, select embedding, validate. Open authenticated update bridge and check releases in background. Resolve explicit roots and registry. | Go |
| cmdRun → [bootstrap](../launcher/internal/bootstrap/) | Prefer complete distribution. Source can run installers and make for missing daemon, agent, UI and optional dbmcp. Vector setup can probe features, fetch models and runtime or prepare Python. Explicit search can prepare SearXNG. Needs executable, network and cache access conditionally. | Go |
| Bootstrap → [Go Run](../launcher/internal/run/run.go) | Verify artifacts and execute selected Node version probe. Create index directory, open logs, start search control. Spawn codeberg-d in its own group with daemon env and resource root PID. | Go keeps supervision, defer Node check under R4 |
| Go → [Rust main](../backend/src/main.rs) | Read worker settings, bind loopback, [load and rediscover](../backend/src/projects/startup.rs) H/projects.json, register keyed roots if supplied, start sampler thread. Explicit roots can start indexing immediately. | Rust keeps search listener |
| Go → Rust GET `/health` | Wait for 2xx or exit, even while indexing. 2 s request timeout, poll every 50 ms for 5 s then 500 ms. Default deadline at least 15 min, scaled by root count. | Go → Rust |
| Go → [frontend](../launcher/internal/run/frontend.go) and OS | Announce URL, probe web TCP every 50 ms for up to 10 s (500 ms dial), invoke open, xdg-open or rundll32 unless restarting. Launch Node web.js with worker path, PID and two bridge credentials, tee output to log. | Go opens same URL on Rust web listener. Rust later supervises Node |
| Go → [Node main](../agent/src/web/main.ts) | Remove bridge URLs and tokens from child environment. Set logs, parse entry, register providers using credential availability, create model defaults and context tracker. Require GET `/projects` before listen. [Migrate](../agent/src/core/projects/migration.ts) legacy sessions, learning, context, specs and logs under lock when applicable. Needs rename and link rights. | Rust private startup, Node retains SDK registration for execution |
| main → Node stores and HTTP | Construct extension and tool stores. Start tools.current asynchronously (search bridge can start service). Await title from models.yml, model-settings.json and available providers, fall back to Codeberg. Bind loopback web port, install shutdown, report setup asynchronously. | Rust R1 |
| Listening → [queue discovery](../agent/src/web/projects/scheduled.ts) | Up to 64 probes concurrently check S/.schedules/queue.json and S/.jobs. Presence can start a handler without a tab. Skip deleted/deleting projects. | Rust R3-2 |
| React or discovery → [Node project factory](../agent/src/web/runtime/project.ts) | Share a promise per project. Set scoped env, logs, daemon URL, canvas, usage, learning, sessions, resources, lazy pool and runs. Start resource registration. Initialize background jobs, list sessions and reconcile unsaved runs from S/.runs. Initialize learning, construct handler and start scheduler. Evict failed initialization for retry. | Rust R2/R3, lazy Node for models |
| Composer → [Node admission](../agent/src/web/runs/routes.ts) | Resolve model and optional instruction file, validate files and history, deduplicate request, persist journal and session ownership. Subscribe from cursor zero. Disconnect does not cancel generation. | Rust R2-4/5 |
| Run → [Node execution](../agent/src/web/runs/execution.ts) | Read journal history, refresh tool env, acquire model pool lease, load context, tools and enabled MCPs. SDK streams reasoning, tools and text. Title generation can start on turns one and three. Append events and results, settle pending writes, save matching session, usage and optional learning, release lease and notify. | Rust commits and streams. Node R4 runs models and proposes events |
| Signal or restart → [Node](../agent/src/web/runtime/shutdown.ts) → [Go](../launcher/internal/run/frontend_stop.go) → Rust | Ctrl-C reaches foreground Node. Go forwards termination/hangup unless ignored. Node stops jobs, resources and learning, closes browser sessions, server, runs and pools, flushes logs (10 s limit). Go allows 15 s plus bounded pipe draining, closes search, signals daemon group and kills after 5 s. Rust drains requests (own limit 10 s) and stops workers. Restart execs installed version after teardown. | Go retains stack shutdown, Rust drains durable work and child |

### Other entry paths

- **No project.** With no roots or catalog entries, daemon health returns
  idle/ready with zero chunks. Node still reads settings and the catalog.
  Static pages, setup, projects, tools and updates work without project
  dispatch. Missing selection gives 404 on project APIs. A missing model
  permits setup. Missing Node currently prevents normal launcher startup.
- **CLI.** Plain `codeberg` enters run. `--root` supplies a startup project,
  `--no-vector` skips embeddings. Direct `codeberg-d` serves the daemon.
  `--capabilities` prints features, `--export-chunks` reads explicit roots,
  `--agent-worker` serves private pipes. Direct `node agent/dist/web.js`
  needs a reachable catalog, lacks launcher bridges by default and needs
  separate shutdown. The TS library's Agent.ask bypasses the web scheduler.
- **[make demo](../scripts/demo.sh).** Bash builds and starts chunk-only Rust,
  waits on GET `/projects`, POSTs a demo project (accepts conflict), clears
  provider keys, launches scripted Node and waits on GET `/api/projects`.
  Vite serves and proxies the UI. Readiness retries every 500 ms up to
  120 times. Exit trap stops child trees. The capture uses this provider
  with the ordinary Go launcher and built SPA.

## Browser dispatch

React calls [Node routing](../agent/src/web/projects/routing.ts) on the web
port. Targets refer to Rust's proposed private web listener unless stated.
Keep these stores off the search listener.

- **Global** bypasses project selection. **Selected** uses X-Codeberg-Project
  or the catalog default (canvas also accepts the project query parameter).
  Reject invalid, unknown or deleting selections. Extensions and handler
  requests hold deletion protection through response completion.
- **Handler** adds project initialization above, even for shared settings
  and unrecognized API paths reaching [dispatch](../agent/src/web/server/routes.ts).
  The [write gate](../agent/src/web/server/write-gate.ts) excludes cleanup
  during writes and active searches. The scheduler checks it too.
- **Origin** accepts absent Origin or HTTP(S) matching Host. **JSON guard**
  adds method and JSON content type validation. Checks vary by route.
  **Keys** means provider availability or credential lookup. **SDK** means
  model execution. Other direct operations require neither, though recovery
  and background work can start independently.

| Scope and method | Browser path | Current Node operation, store and access | Target |
|---|---|---|---|
| Global GET | `/`, `/docs`, `/canvas`, `/assets/*`, other non-API paths | Safe static reads, immutable files, missing asset 404, revalidated SPA index, embedded fallback and canvas CSP | R1-2 |
| Global GET | `/api/setup` | Catalog, settings and keys, missing provider names. Router currently has no method guard | R1-4 |
| Global GET, POST | `/api/projects` | Rust catalog read with cached fallback or JSON guard add, refresh and handle conflicts | R1-3 |
| Global PATCH, DELETE | `/api/projects/:id` | JSON guard rename or delete index/all. Recheck catalog, block busy deletion, dispose runtime, Rust removes selected data | R1-3 |
| Global POST | `/api/projects/pick-directory`, `/api/config/open-directory` | JSON guard. Rust native chooser or Node OS opener for H, desktop access | R3-5a |
| Global GET, PUT | `/api/settings/tools` | Origin, JSON guard on write. Read/write H/tool-settings.json, reconcile search bridge, cancel disabled browser tasks | R3-3 + Go |
| Global GET, POST | `/api/update` (GET), `/api/update/check`, `/api/update/restart` (POST) | Origin, JSON guard on writes. Private Go status, network check or restart | R3-5b + Go |
| Selected GET, POST | `/api/project/status` (GET), `/api/project/retry` (POST) | Rust scoped health may initialize index. Origin on retry, evict runtime | R1-3 |
| Selected GET, POST, PATCH | `/api/extensions`, POST `/api/extensions/skills/preview` | Read project and user skills and MCP config, preview, add or toggle. Origin on writes, configured sources may need network | R3-3 |
| Handler GET | `/api/meta`, `/api/commands` | Model settings and keys for title/learning flag, command catalog for completion | R1-4, R3-3 |
| Handler GET, PUT | `/api/models` | Shared catalog and selections, keys. Atomic settings write can refresh evaluations | R1-4 |
| Handler GET | `/api/sessions`, `/api/sessions/:id`, `/api/chat-search` | List/filter, load or page, search text and pins. S JSON metadata repair, attachment reads or native SQLite | R2-1/2 |
| Handler GET, PATCH | `/api/sessions/:id/context` (GET), `/api/sessions/:id/pins` | Read context stats or read/change pinned message IDs in S | R2-2/3 |
| Handler PUT, PATCH, DELETE | `/api/sessions/:id` | Save/branch, fork canvas, record learning, edit metadata, remove after job/run checks. S, blobs, revisions | R2-3 |
| Handler POST | `/api/chat` | Origin, keys and SDK. Admission, journal and stream described above | R2-4 + Node R4 |
| Handler GET, POST | `/api/chat/:id/run`, `/api/chat/:id/stream` (GET), `/api/chat/:id/stop` (POST) | Status, cursor replay, live subscription or JSON guard cancellation by run/request ID | R2-4/5 |
| Handler GET, POST | `/api/schedules`, `/api/schedules/:id/subagents` (GET), `/api/schedules/:id/cancel` (POST) | Queue, progress and background job state, JSON guard cancel. Due prompts later need SDK | R3-2 |
| Handler GET | `/api/settings/usage`, `/api/settings/resources` | Shared usage ledger, process metrics and disk history by cursor | R3-1 |
| Handler GET, POST | `/api/settings/cleanup` | Preview retention or JSON guard deletion across project stores with write exclusion | R2-3 |
| Handler GET | `/api/source` | Resolve cited file and line via scoped daemon tools, source read | R3-3 |
| Handler GET, PUT, POST | `/api/settings/canvas` (GET/PUT), `/api/canvas/scene` (GET/POST) | Local origin, JSON guard writes. Settings and enabled scene, ETag, revision and file access | R3-4 |
| Handler GET, PUT, POST | `/api/settings/themes` (GET/PUT), `/api/themes/generate` (POST) | Saved theme reads/writes in Rust; generation needs JSON guard, keys, SDK, chat usage | R3-4 + Node R4 |

### Knowledge and learning

All [learning routes](../agent/src/web/learning-routes.ts) under
`/api/learning` require a handler with the service enabled. Node currently
owns P/learning. R3-4 moves local reads, decisions and storage to Rust,
R3-2 owns the queue and R4 keeps model-driven jobs in Node with provider
credentials. Knowledge captures findings for future answers. Learning
collects reviewed examples for training and evaluation.

| React method | Path | Node access and effects |
|---|---|---|
| GET, PUT | `/api/learning/settings` | Read settings or JSON guard update and reconcile jobs |
| GET | `/api/learning/status` | Read activity, job or queue counts |
| GET | `/api/learning/knowledge` | Read saved source-backed Knowledge findings without starting Node |
| GET, POST | `/api/learning/feedback` | Read ratings or load chat, record session and rating when history capture is enabled |
| GET, POST | `/api/learning/review` (GET), `/api/learning/review/:id` | Read dashboard or candidate, record training, evaluation or dismissal decision if enabled |
| GET | `/api/learning/evaluations`, `/api/learning/evaluations/:id` | Read jobs and reports. Review or reconciliation triggers execution |
| GET, POST | `/api/learning/dreaming`, `/api/learning/dreaming/:id` | Read reports, JSON guard request consolidation or decide on a report |
| GET, POST | `/api/learning/codebase` | Inspect notes or origin-checked study request. Study needs source access and SDK |
| GET | `/api/learning/portable`, `/api/learning/portable/status` | Opted-in memory download or pending status |
| GET | `/api/learning/export` | Read selected dataset and return JSONL |

## Internal listeners

| Caller → owner | Methods and paths | Required access and destination |
|---|---|---|
| Node → [Rust registry](../backend/src/projects/routes.rs) | GET/POST `/projects`, PATCH/DELETE `/projects/:id`, POST `/projects/:id/retry`, POST `/projects/pick-directory` | Catalog and root discovery, atomic catalog write, index or project data deletion, runtime eviction and desktop picker. Mutation origin check. Keep in Rust |
| Go, Node and direct clients → [Rust API](../backend/src/api/mod.rs) | GET `/health`, `/tools`, `/search`, POST `/tools/call`, `/tools/batch` | Default project or prefix with `/projects/:id`. Resolving target can initialize index and watchers. Source and index reads, optional vector credentials, tool-dependent Git, network or command permissions. Batch is read-only. Keep in Rust. See [HTTP contract](../backend/docs/http.md) |
| Node monitor → [Rust collector](../backend/src/api/resources.rs) | POST `/resources/clients`, GET `/resources`, POST `/resources/refresh` | Register PID, read process and disk history or signal rescan. Global, outside project dispatch. Rust R3-1 |
| Node update control → Go | GET `/`, POST `/check`, POST `/restart` | Separate authenticated loopback listener. Release metadata, download and exec privileges. Go retains control behind private Rust client |
| Node tool settings → Go | GET/PUT `/` on separate search bridge | Bearer token, managed service status and desired state. Even reading settings can send PUT. Keep lifecycle with Go |

## Wakeups and optional children

These are conditional paths identified in source. The trace records only
the calls seen on the synthetic journey. Purely visual animation timers
are outside the runtime boundary.

| Caller → owner | Trigger, state and permissions | Destination |
|---|---|---|
| Go → update manager | Check now and every 6 h. Installed builds can stage upgrades, prune releases and renew leases every 5 min. Network, install directory and locks | Go |
| Node → Go search controller | 5 s bridge deadline. Opt-in install and start SearXNG, poll health every 300 ms, stop on disable or shutdown. Needs local port, install files and outbound search | Go |
| Node → project service | 15 s normal deadline, 1.5 s catalog refresh fallback on timeout/unreachable, 120 s delete, 310 s picker with 300 s Rust limit. Rust runs osascript, PowerShell, zenity or kdialog. Node opens H with open, PowerShell or xdg-open (10 s). Never replay uncertain writes | R1-3, R3-5a |
| Rust → [index updater](../backend/src/index/watch/update.rs) | File notifications, 100 ms quiet period, 2 s maximum settle, 1 s idle tick, rescan every 10 min with watcher or 1 min without, retry up to 60 s. Read roots, write caches, optional Python embedding child or external vector service | Rust |
| Agent tools → Rust workspace | Git queries, explicit pull or configured pipeline command can spawn subprocesses. Repository, remote and execution access depends on tool | Rust |
| Node → [collector](../agent/src/web/resource-monitor/collector.ts) | 1 s daemon request, 30 s retry. Rust samples every 10 s, disk every 5 min, retains 1 h. Fallback Node worker thread runs initial scan and same periodic samples, may execute ps. Stop fallback on successful registration | R3-1 |
| Node → [scheduler](../agent/src/web/schedules/scheduler.ts) | Tick each second per initialized project, check gate, reserve and settle work in S. Durable job state survives closed tabs. Due prompts can require SDK | R3-2 + R4 |
| Node → [learning lifecycle](../agent/src/core/learning/service/lifecycle.ts) | Reconcile queue and jobs, refresh knowledge, schedule dreaming, portable sync, evaluations and studies, recover outages, sync watcher and wake worker. Refresh every 2 min and retry at next due time. P/learning writes, optional Git version reads and SDK | R3-2/4 + R4 |
| Node → [local worker](../backend/docs/agent-worker.md) | Optional trusted codeberg-d capability probe (5 s), private worker pipes for context, history, SQLite, journal payloads, transfers and datasets. Close after 1 s idle. Never replay uncertain commits | Rust libraries, preserve store format |
| Node → agent and tools | Stream keepalive 15 s. Provider total and idle deadlines, tool and web timeouts, cancellation and retry waits. Optional stdio MCPs including dbmcp, remote MCPs, isolated Python script, uv browser helper and browser processes. Browser forced stop after 5 s. Require only configured roots, credentials and execution/network rights | Node R4 execution, Rust supervises and owns durable state |
| React → web server | Deferred session refresh, catalog retries, project and learning activity polls (2 s), schedules (5 s), starting tools (1.5 s), updates (1 s active, 5 min idle, 30 s retry). Context busy 2 s/retry 5 s, detached runs 2 s/retry 10 s. Resource, scene, study and dreaming views poll while mounted. Visibility, request deadlines and reconnect logic live in [UI hooks](../agent/web-ui/src/lib/) | React keeps interaction, Rust serves local state |
