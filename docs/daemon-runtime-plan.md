# Daemon runtime migration plan

**Goal.** Open Codeberg, browse and search saved chats, inspect a project,
change settings and search code without starting Node. Start the TypeScript
agent when a user or a due job needs model execution. Keep the first answer
fast and the machine quiet after the last run finishes.

**Starting point.** Reviewed against `2fbd4d6` (#82). The earlier startup PRs are
part of the baseline. **Next up is R2-5c.** This is the working tracker for the migration.
Keep the [performance plan](performance-plan.md), [agent rewrite plan](agent-rewrite-plan.md)
and [handoff](performance-handoff.md) as the record of earlier experiments.

## What runs where

Today the Go launcher waits for daemon health, starts Node and opens the
browser on the web port. Node loads the catalog, migrates project data,
serves the app, restores queues and builds project handlers. Some operations
already use a second invocation of the Rust binary over private pipes.
Read the [worker runbook](../backend/docs/agent-worker.md) before changing it.
A fast worker operation still leaves Node on the startup path.

| Owner | Keep or move here | Boundary |
|---|---|---|
| Go launcher | Installation, upgrades, configuration, browser launch, process supervision and shutdown | Select a compatible stack before taking ownership of ports or data. Keep the current web URL. |
| Rust daemon | Existing indexing, watching, tools and project registry, plus browser HTTP, local storage, recovery, timers, accounting and resource policy | Use a separate loopback web listener. Keep private chat and settings access off the search API. Reuse Rust libraries behind the private worker. |
| TypeScript agent | Provider SDKs, prompt construction, context selection, tool decisions, generation, model-driven learning and evaluation | A supervised Node child receives scoped work over a private channel. It can request data and propose events. Rust owns durable commits. |
| React | Rendering, interaction, browser state and reconnect UI | Preserve the browser API, project selection, errors, event order and resume cursors. |

A source lookup can stay in Rust. Asking a model to explain it starts the
agent. Saving a schedule stays in Rust. A scheduled prompt can start the
agent even with every tab closed. Classify mixed features operation by operation.

## Rules for every item

1. Follow [AGENTS.md](../AGENTS.md). Pick one ID and one independently
   reversible change. Split a row into suffixed IDs before touching several
   owners. Add a failing regression or parity test first.
2. Write the claim and capture the parent before implementation. Compare
   against the simplest TypeScript change, including IPC, copies and child
   processes. Apply the [measurement protocol](#measurement-protocol).
   Contract and instrumentation changes need passing checks and a working
   consumer or replay. Claim a performance win only outside measured noise.
3. Each change updates its row, the [change log](#change-log) and the next
   step in the same PR. Keep the opening next item current. Log failed attempts, follow-up fixes, default changes
   and reversions separately. Preserve prior results. Use a PR number or
   tested revision, then add the squash SHA at the next reconciliation.
4. Run the affected suites. Use `make check` for Rust, `make agent-check`
   for agent and UI and `make launcher-check` for Go. Exercise the packaged
   stack when ownership crosses a process. Record skips and failed retries.
   Maintain [HTTP contracts](../backend/docs/http.md), the worker runbook,
   in-app docs and changelog when their behaviour changes.
5. Keep one writer per store and one scheduler per queue. Compare reads on
   isolated copies. Never shadow a real mutation, tool call or provider request.
   Make opt-in, default-on and legacy removal separate decisions.

**Status key.** `[ ]` planned, `[~]` in progress or partial, `[!]` blocked,
`[x]` verified and merged, `[-]` rejected or reverted. For partial work give
the remaining gate. For a blocker give the dependency. For a completed row
link the change and evidence. Rate win and risk high, medium or low after
measurement. Use “unknown” until then.

In the tables, `web/` and `core/` are relative to `agent/src/`. Paths
describe the current implementation. The listener, child protocol and
rollout controls are proposed work.

## R0 — baseline and contracts

| ID | Change | Where | Done when | Status |
|---|---|---|---|---|
| R0-1 | Inventory every startup call, route, timer and child process | `launcher/internal/run/`, `agent/src/web/{main,projects,server}.ts`, `web/server/routes.ts`, `backend/src/api/` | A trace from launch through first answer and shutdown maps each operation to its caller, owner, store, required permissions and proposed destination. Include CLI, demo and no-project startup. | [~] Codex · [inventory](daemon-runtime-inventory.md) and [replay](benchmarks/daemon-runtime/R0-1/demo/README.md) verified on `cf2409b0`. [#84](https://github.com/Midwayne/codeberg/pull/84) on develop, awaiting review |
| R0-2a | Benchmark saved history, first answer and repeat answer | [Launcher-to-browser harness](../scripts/perf/runtime_bench.py) | One command creates synthetic homes and verifies real browser and persisted output. Five pairs of unchanged builds establish noise. | [~] Codex · [samples and replay](benchmarks/daemon-runtime/R0-2a/unchanged/README.md) on `d01254b0`. [#85](https://github.com/Midwayne/codeberg/pull/85) on develop, awaiting review |
| R0-2b | Benchmark browsing and mutations during indexing | Extend the R0-2a fixture and browser harness | Measure the browse and edit journey below, including project isolation, output equality, disk reads, IPC and concurrent search. | [~] Codex · [5 pairs](benchmarks/daemon-runtime/R0-2b/unchanged/README.md) on `26c453a7`. [#86](https://github.com/Midwayne/codeberg/pull/86) on develop, awaiting review |
| R0-2c | Measure idle and busy processes | Extend the R0-2a launcher lifecycle | Report per-process and combined samples, tab visibility, queue lateness and concurrency. Add worker readiness and post-idle answer timing when R4 introduces the worker. | [~] Codex · [smoke and command](benchmarks/daemon-runtime/R0-2c/smoke/README.md). [#87](https://github.com/Midwayne/codeberg/pull/87) on develop. [Full retry](benchmarks/daemon-runtime/R0-2c/full/README.md) complete. Worker checks deferred to R4. Kernel exposes voluntary switches only |
| R0-2d | Extend the storage and scale matrix | Browser harness and replay instructions | Cover empty home, cold and warm restarts, upgrade, alternate stores, scale and corrupt records. Keep each baseline separate. | [~] Codex · [11 paired cases](benchmarks/daemon-runtime/R0-2d/matrix/README.md) on `a49a6e4a`. [#88](https://github.com/Midwayne/codeberg/pull/88) on develop |
| R0-2e | Replay failure and recovery paths | Disposable homes and demo provider | Simulate slow and full disk, delayed daemon and provider, interrupted connections and worker loss. Verify no duplicate effects or uncertain write replay. | [~] Codex · [fault replay](benchmarks/daemon-runtime/R0-2e/replay/README.md) on `7805830c`. [#89](https://github.com/Midwayne/codeberg/pull/89) on develop, awaiting review |
| R0-3 | Freeze the browser and worker contracts | `web/http.ts`, `web/projects/routing.ts`, `web/server/write-gate.ts`, `backend/docs/` | Replay fixtures cover status, headers, bodies, stream order, cancellation, origin checks and project isolation. Record capability versions and unsupported combinations. | [~] Codex · [live contract replay](../backend/docs/agent-worker.md#replay-the-migration-contract) on `91fd5203`. [#90](https://github.com/Midwayne/codeberg/pull/90) on develop, awaiting review |
| R0-4a | Explain failed worker handshakes | `agent/src/core/local-worker.ts` | Failed probes give recovery guidance without exposing command output. Retry only the next request. | [~] Codex · [worker tests](../agent/src/core/local-worker.test.ts) and packaged replay against `d9ee3003`. [#91](https://github.com/Midwayne/codeberg/pull/91) on develop, awaiting review |
| R0-4b | Prove startup and rollback selection | `launcher/internal/run/`, `backend/src/main.rs`, `agent/src/core/local-worker.ts` | An older daemon, disabled worker, missing Node or failed handshake produces the documented fallback or actionable error. A single owner binds each port. | [~] Codex · [packaged replay](../backend/docs/agent-worker.md#startup-and-rollback-replay) on `0ed4c2ba`. [#92](https://github.com/Midwayne/codeberg/pull/92) on develop, awaiting review |

**R0-1 finding.** A context read for a blank chat can initialize project
services before the saved list loads. R0-2a records browser request starts separately from the list response.
R0-2c still needs to isolate queue recovery inside the server. Use the
[observed request order](benchmarks/daemon-runtime/R0-1/demo/trace.txt)
as one example. Concurrent requests can arrive in another order.

## R1 — serve the first page from Rust

Requires R0. Keep Node running during this phase so each route can move alone.

| ID | Change | Where | Verify with | Status |
|---|---|---|---|---|
| R1-1a | Support a private Unix socket in the agent | `web/main.ts`, build metadata | Preserve direct mode. Test host, origin, streaming, shutdown and unsafe directories. | [~] Codex · [private bundle replay](benchmarks/daemon-runtime/R1-1/README.md#agent-endpoint) against `35f55329`. Full suite passed. [#93](https://github.com/Midwayne/codeberg/pull/93) on develop, awaiting review |
| R1-1b | Bind the loopback web port and forward to that socket in Rust | `backend/src/main.rs`, web listener | Test backpressure, disconnect, private route isolation, origin checks and shutdown. | [~] Codex · [proxy checks](benchmarks/daemon-runtime/R1-1/README.md#rust-listener) against `8467cd77`. [#94](https://github.com/Midwayne/codeberg/pull/94) on develop, awaiting review |
| R1-1c | Select compatible listeners before startup, behind launcher opt-in | `launcher/internal/run/` | Check protocol versions, single ownership, readiness and rollback. Compare first HTML and first token with the direct path. | [~] Codex · [paired timings and rollback](benchmarks/daemon-runtime/R1-1/README.md#launcher-opt-in-and-rollback) against `cc72fdd2`. Node default. [#95](https://github.com/Midwayne/codeberg/pull/95) on develop, awaiting review |
| R1-2a | Serve public compiled files, docs and setup shell from an explicit static root | `backend/src/web/` | Verify deep links without Node, MIME and cache policy, canvas CSP, missing assets and traversal rejection. Retain Node fallback for the unbundled chat page. | [~] Codex · [standalone docs replay](benchmarks/daemon-runtime/R1-2/README.md) against `550cb75d`. [#96](https://github.com/Midwayne/codeberg/pull/96) on develop, awaiting review |
| R1-2b | Supply the installed UI root with override support and verify first paint | `launcher/internal/run/` | Check built UI and fallback with no configured project or model. Compare first paint with R1-1c, retaining direct mode as default. | [~] Codex · [launcher comparison](benchmarks/daemon-runtime/R1-2/README.md#launcher-verification) against `550cb75d`. [#97](https://github.com/Midwayne/codeberg/pull/97) on develop, awaiting review |
| R1-3a | Refresh Node project selection when the private registry generation changes | `web/projects/`, agent manifest | Test two tabs, stale selection, failed refresh and unchanged direct mode. | [~] Codex · [private generation protocol](../backend/docs/agent-worker.md#private-project-generation) against `9c900bf1`. Full suite passed. [#98](https://github.com/Midwayne/codeberg/pull/98) on develop, awaiting review |
| R1-3b | Serve the browser catalog from the existing Rust registry | `backend/src/projects/`, web listener | Preserve paths, metadata, default selection, migration boundaries and invalidation on mutation. | [~] Codex · [shared catalog](../backend/docs/http.md#local-browser-projects) against `58c69dd7`. [#99](https://github.com/Midwayne/codeberg/pull/99) on develop, awaiting review |
| R1-3c | Resolve project status in Rust | Registry and web listener | Verify isolation across selections, unavailable directories, deletion guard and status errors. | [~] Codex · [project health tests](../backend/src/web/status_test.rs) against `9902b4d7`. [#100](https://github.com/Midwayne/codeberg/pull/100) on develop, awaiting review |
| R1-3d | Select local project reads for compatible stacks | Go launcher and packaged replays | Verify add, rename, retry, delete, legacy migration lock, slow or dropped services, restarts, external daemon fallback and two-tab parity. | [~] Codex · [five pairs and lifecycle replay](benchmarks/daemon-runtime/R1-3/README.md) against `082b9e06`. One early launch exit remains unexplained. [#101](https://github.com/Midwayne/codeberg/pull/101) on develop, awaiting review |
| R1-4a | Preserve unknown model settings during the migration | `web/model-selection/` | Save validated changes atomically without losing stored extensions or accepting unknown client fields. | [~] Codex · [settings regressions](../agent/src/web/model-selection/settings.test.ts) against `4b88446e`. [#103](https://github.com/Midwayne/codeberg/pull/103) on develop, awaiting review |
| R1-4b | Freeze setup and catalog parity | `web/setup/`, `core/models-file.ts`, replay fixtures | Cover empty, malformed, missing-key and configured catalogs. No credentials in responses or provider calls. | [~] Codex · [five-state replay](../backend/docs/http.md#browser-model-setup) against `62423cba`. [#104](https://github.com/Midwayne/codeberg/pull/104) on develop, awaiting review |
| R1-4c1 | Answer empty setup in Rust behind an explicit flag | Rust browser listener | Match no-model output with no agent. Delegate on either file, metadata uncertainty or absent negotiation. | [~] Codex · [empty setup](../backend/docs/http.md#empty-setup-in-the-rust-listener) against `69c15660`. [#105](https://github.com/Midwayne/codeberg/pull/105) on develop, awaiting review |
| R1-4c2 | Negotiate empty setup for local opt-in launches | Go launcher | Require daemon support, compatible local agent and no model override. Replay R1-4b, pause Node, verify rollback. | [~] Codex · [empty setup comparison](benchmarks/daemon-runtime/R1-4/README.md) against `1c919d81`. [#106](https://github.com/Midwayne/codeberg/pull/106) on develop, awaiting review |
| R1-4c3a | Resolve saved roles against normalized catalog defaults | Rust resolver and Node replay | Compare legacy names, duplicate wire names, removed models, unavailable providers, decisions and private extensions with live Node responses. | [~] Codex · [normalized replay](benchmarks/daemon-runtime/R1-4/README.md#configured-model-choices) against `4f0c152a`. [#107](https://github.com/Midwayne/codeberg/pull/107) on develop, awaiting review |
| R1-4c3b | Provide normalized defaults privately | Agent model selection | Bind defaults to the exact YAML input. Exclude saved choices and credentials. No public snapshot endpoint. | [~] Codex · [private model defaults](../backend/docs/agent-worker.md#private-model-defaults) against `aa21f252`. [#108](https://github.com/Midwayne/codeberg/pull/108) on develop, awaiting review |
| R1-4c3c | Read configured setup and model selections in Rust | Browser routes | Verify source freshness, project admission, deletion, unsupported configurations and fallback before launcher selection. | [~] Codex · [configured reads](../backend/docs/http.md#configured-browser-reads) against `0009488f`. [#109](https://github.com/Midwayne/codeberg/pull/109) on develop, awaiting review |
| R1-4c3d | Negotiate configured reads | Launcher | Require compatible components. Compare to R1-4b and test rollback under edits before writes. | [~] Codex · [paired launches and edits](benchmarks/daemon-runtime/R1-4/README.md#configured-launcher-replay) against `0f383ca8`. [#110](https://github.com/Midwayne/codeberg/pull/110) on develop, awaiting review |
| R1-4d1 | Capture model write behavior before transfer | Packaged replay | Compare concurrent partial saves, rejection, private fields, corruption, repair, atomic visibility and restart. | [~] Codex · [save contract](benchmarks/daemon-runtime/R1-4/README.md#model-save-contract) against `11c6248a`. [#111](https://github.com/Midwayne/codeberg/pull/111) on develop, awaiting review |
| R1-4d2 | Commit validated settings at a fixed private destination | Rust daemon | Serialize commits, check the prior version, sync and replace atomically. Exercise rejection, I/O failure and shutdown. No public write route. | [~] Codex · [private model commits](../backend/docs/agent-worker.md#private-model-commits) against `67cf408b`. [#112](https://github.com/Midwayne/codeberg/pull/112) on develop, awaiting review |
| R1-4d3 | Delegate durable saves behind explicit negotiation | Agent settings | Keep validation and learning refresh. Never replay uncertain commits or fall back to a second writer. | [~] Codex · [uncertain commit regression](../agent/src/web/model-selection/writer.test.ts) against `a92bd67c`. [#113](https://github.com/Midwayne/codeberg/pull/113) on develop, awaiting review |
| R1-4d4 | Negotiate one writer and verify rollback | Launcher | Compare R1-4d1 outcomes and failure injection in isolated homes, then restart in direct mode. | [~] Codex · [writer failure replay](benchmarks/daemon-runtime/R1-4/README.md#negotiated-settings-writes) against `83a0e338`. [#114](https://github.com/Midwayne/codeberg/pull/114) on develop, awaiting review |

## R2 — saved chats and durable runs

Start read-only comparisons after R0. Route through R1 only after parity.
Keep JSON and explicitly converted SQLite homes as independent fixtures.

| ID | Change | Where | Verify with | Status |
|---|---|---|---|---|
| R2-1a | Freeze sidebar parity | Packaged JSON and SQLite replay | Compare every row, ties, unread flags, pinning, archiving, parent ids, warm reads and restart. | [~] Codex · [sidebar replay](benchmarks/daemon-runtime/R2-1/README.md) against `eff8a121`. [#115](https://github.com/Midwayne/codeberg/pull/115) on develop, awaiting review |
| R2-1b | Compare read-only JSON summaries | Rust sidebar reader | Bind sidecars to file identity. Stream missing summaries serially, reject links and mixed stores, and match captured rows. | [~] Codex · [JSON comparison](benchmarks/daemon-runtime/R2-1/README.md#json-comparison) against `c6203bd9`. [#116](https://github.com/Midwayne/codeberg/pull/116) on develop, awaiting review |
| R2-1c | Reuse SQLite listing for read-only comparisons | Rust session query | Share ordering and metadata projection. No database creation, conversion or mixed stores. | [~] Codex · [read-only comparison](benchmarks/daemon-runtime/R2-1/README.md#sqlite-comparison) against `9a646b00`. [#117](https://github.com/Midwayne/codeberg/pull/117) on develop, awaiting review |
| R2-1d1 | Measure unchanged sidebar launches | History harness | Sample simultaneous peak application RSS and first visible chat on both stores. | [~] Codex · [unchanged launches](benchmarks/daemon-runtime/R2-1/README.md#unchanged-launch-noise) against `6d181293`. [#118](https://github.com/Midwayne/codeberg/pull/118) on develop, awaiting review |
| R2-1d2 | Compare isolated list readers | Disposable bundles | Preserve project and recovery checks. Measure first visible chat, open and peak RSS against unchanged launches. | [~] Codex · [isolated builds](benchmarks/daemon-runtime/R2-1/README.md#isolated-list-comparison) against `b6c62b05`. [#119](https://github.com/Midwayne/codeberg/pull/119) on develop, awaiting review |
| R2-1d3 | Gate local list reads | Browser listener | Verify fresh and stale rows, project boundaries and startup recovery before selecting local reads. Retain Node if parity or cost gates fail. | [-] Codex · [recovery gate](benchmarks/daemon-runtime/R2-1/README.md#recovery-gate) against `91f03632`. Keep Node until R2-5 and sidecar parity. [#120](https://github.com/Midwayne/codeberg/pull/120) on develop, awaiting review |
| R2-2a | Capture page behavior | Packaged replay | Compare full records and page slices including offsets, limits, metadata, missing ids and project selection across JSON and SQLite. | [~] Codex · [page contract](benchmarks/daemon-runtime/R2-2/README.md#browser-pages) against `97abb6cc`. [#121](https://github.com/Midwayne/codeberg/pull/121) on develop, awaiting review |
| R2-2b | Compare JSON pages | Rust transcript reader | Stream past unrequested messages, preserve selected payloads and metadata, reject invalid ids and links. Keep blob reads separate. | [~] Codex · [stored JSON](benchmarks/daemon-runtime/R2-2/README.md#stored-json-pages) against `7466855c`. [#122](https://github.com/Midwayne/codeberg/pull/122) on develop, awaiting review |
| R2-2c | Compare SQLite pages | Rust session query | Share worker selection and transaction semantics. Fetch only requested rows, preserve metadata and compare with R2-2a. | [~] Codex · [stored SQLite](benchmarks/daemon-runtime/R2-2/README.md#stored-sqlite-pages) against `d3ed2ace`. [#123](https://github.com/Midwayne/codeberg/pull/123) on develop, awaiting review |
| R2-2d1 | Capture paged attachment behavior | Packaged replay | Compare nested and repeated references, missing blobs and project and chat boundaries on JSON and offline SQLite copies. | [~] Codex · [attachment replay](benchmarks/daemon-runtime/R2-2/README.md#attachment-pages) against `15a1799b`. [#124](https://github.com/Midwayne/codeberg/pull/124) on develop, awaiting review |
| R2-2d2 | Compare selected attachment reads | Rust session pages | Resolve only references in selected pages. Reject links and references outside the owning project and chat. Match R2-2d1. | [~] Codex · [selected blobs](benchmarks/daemon-runtime/R2-2/README.md#selected-blob-restoration) against `41c63179`. [#125](https://github.com/Midwayne/codeberg/pull/125) on develop, awaiting review |
| R2-2e1 | Capture chat search responses | Packaged replay | Compare full results, Unicode snippets, fallback ids, title and message order, exclusions and limits on both stores. | [~] Codex · [search responses](benchmarks/daemon-runtime/R2-2/README.md#search-contract) against `5d9ddb8a`. [#126](https://github.com/Midwayne/codeberg/pull/126) on develop, awaiting review |
| R2-2e2 | Compare message matching | Rust text matching | Match conversational text, whitespace, case and UTF-16 positions. Identify unsupported locales and split characters. | [~] Codex · [UTF-16 comparison](benchmarks/daemon-runtime/R2-2/README.md#message-matching) against `22a8fe7c`. [#127](https://github.com/Midwayne/codeberg/pull/127) on develop, awaiting review |
| R2-2e3 | Compare JSON chat search | Rust session reader | Verify ordered title and message hits, blob-backed text, limits and one-chat-at-a-time reads against R2-2e1. | [~] Codex · [JSON search](benchmarks/daemon-runtime/R2-2/README.md#json-chat-search) against `4601e8fa`. [#128](https://github.com/Midwayne/codeberg/pull/128) on develop, awaiting review |
| R2-2e4 | Compare SQLite chat search | Rust session queries | Reuse worker filtering. Match JSON results and check selected candidates and transaction boundaries. | [~] Codex · [SQLite search](benchmarks/daemon-runtime/R2-2/README.md#sqlite-chat-search) against `e2345ffc`. [#129](https://github.com/Midwayne/codeberg/pull/129) on develop, awaiting review |
| R2-2f1 | Capture pinned scopes | Packaged search replay | Compare empty and filtered queries, previews, missing ids, title-only results and invalid scope handling. | [~] Codex · [pinned scopes](benchmarks/daemon-runtime/R2-2/README.md#pinned-search-contract) against `ca1ae575`. [#130](https://github.com/Midwayne/codeberg/pull/130) on develop, awaiting review |
| R2-2f2 | Compare pinned chats | Rust search | Select pinned rows before opening chats and return title-only results on empty input in both stores. | [~] Codex · [pinned chat comparison](benchmarks/daemon-runtime/R2-2/README.md#pinned-chat-comparison) against `3240b542`. [#131](https://github.com/Midwayne/codeberg/pull/131) on develop, awaiting review |
| R2-2f3 | Compare pinned messages | Rust search | Preserve message order, id fallback, selected text and UTF-16 previews while excluding unpinned content. | [~] Codex · [pinned message comparison](benchmarks/daemon-runtime/R2-2/README.md#pinned-message-comparison) against `b8d85903`. [#132](https://github.com/Midwayne/codeberg/pull/132) on develop, awaiting review |
| R2-2g1 | Measure unchanged browsing | Release browser harness | Establish paired noise for paging, search, response bytes, disk reads and concurrent search during indexing. | [~] Codex · [unchanged browsing](benchmarks/daemon-runtime/R2-2/README.md#unchanged-browsing) against `64d793eb`. [#133](https://github.com/Midwayne/codeberg/pull/133) on develop, awaiting review |
| R2-2g2 | Compare isolated page and search calls | Disposable bundles | Keep project selection and recovery, compare full responses, process overhead, IPC bytes, disk reads and timing per operation. | [~] Codex · [isolated browsing](benchmarks/daemon-runtime/R2-2/README.md#isolated-browsing-comparison) against `e41840d4`. [#134](https://github.com/Midwayne/codeberg/pull/134) on develop, awaiting review |
| R2-2g3 | Gate browser reads by operation | Browser listener | Check project separation, startup recovery, rejected reads and rollback. Retain Node where parity or timing gates fail. | [-] Codex · [dispatch gate](benchmarks/daemon-runtime/R2-2/README.md#read-dispatch-gate) against `0ee698ba`. Keep Node until recovery and parity gates pass. [#135](https://github.com/Midwayne/codeberg/pull/135) on develop, awaiting review |
| R2-3a1 | Capture session mutations across tabs | Packaged replay | Race browser saves, manual titles and independent flags. Check rejected edits, project isolation, deletion and prior listener restart on JSON and SQLite. | [~] Codex · [concurrent mutation replay](benchmarks/daemon-runtime/R2-3/README.md#concurrent-browser-edits) against `a1169652`. [#136](https://github.com/Midwayne/codeberg/pull/136) on develop, awaiting review |
| R2-3a2 | Check tagged JSON rollback | Published session reader | Open edited JSON and a verified offline SQLite export through the v2.1.0 reader without changing source homes. | [~] Codex · [tagged reader rollback](benchmarks/daemon-runtime/R2-3/README.md#tagged-reader-rollback) against `f9cf9b56`. [#137](https://github.com/Midwayne/codeberg/pull/137) on develop, awaiting review |
| R2-3b | Capture busy and cleanup behavior | Browser write gate and resources | Exercise cleanup during streams, disconnected clients, competing cleanup and ordinary writes. Verify busy responses and recovery. | [~] Codex · [cleanup gate](benchmarks/daemon-runtime/R2-3/README.md#cleanup-during-writes) against `24956a31`. Bulk cleanup excludes SQLite. [#138](https://github.com/Midwayne/codeberg/pull/138) on develop, awaiting review |
| R2-3c1 | Protect JSON data after failed deletes | Session deletion | Inject a failed primary unlink. Preserve the record and related files, report failure and verify retry and restart. | [~] Codex · [failed JSON removal](benchmarks/daemon-runtime/R2-3/README.md#failed-json-removal) against `4f8d035f`. [#139](https://github.com/Midwayne/codeberg/pull/139) on develop, awaiting review |
| R2-3c2 | Exercise storage failures and revision conflicts | JSON and SQLite persistence | Check low disk, a rolled-back SQL transaction, stale revisions and acknowledged content after restart. | [~] Codex · [failure and conflict replay](benchmarks/daemon-runtime/R2-3/README.md#failed-replacements-and-stale-revisions) against `a63c8305`. [#140](https://github.com/Midwayne/codeberg/pull/140) on develop, awaiting review |
| R2-3c3 | Check interruption around deletion | Session and resource cleanup | Stop between primary deletion and dependent cleanup. Preserve unrelated chats, prevent resurrection and test idempotent retry. | [~] Codex · [interrupted deletion](benchmarks/daemon-runtime/R2-3/README.md#interrupted-deletion) against `d6a36627`. [#141](https://github.com/Midwayne/codeberg/pull/141) on develop, awaiting review |
| R2-3d1 | Measure unchanged edits per store | Packaged session replay | Alternate five pairs on fresh homes. Check rename, pin, archive, replace and delete, payloads, persisted state and rollback before setting a timing gate. | [~] Codex · [unchanged edit timing](benchmarks/daemon-runtime/R2-3/README.md#unchanged-edit-timing) against `8a9aed58`. [#142](https://github.com/Midwayne/codeberg/pull/142) on develop, awaiting review |
| R2-3d2 | Gate JSON mutation and cleanup ownership together | JSON session store, browser write gate and cleanup | Prove single ownership across recovery, browser and run writes. Require R2-3a–c, parent timing and previous-reader rollback. Keep Node on failure. | [!] Codex · [JSON writer gate](benchmarks/daemon-runtime/R2-3/README.md#json-writer-gate) against `65b6f58a`. Retain Node until R2-4 and R2-5. [#143](https://github.com/Midwayne/codeberg/pull/143) on develop, awaiting review |
| R2-3d3 | Gate SQLite mutation and cleanup ownership together | Worker revisions, browser write gate and cleanup | Require the same gates, explicit bulk cleanup scope and verified export rollback. Keep the existing writer on failure. | [!] Codex · [SQLite writer gate](benchmarks/daemon-runtime/R2-3/README.md#sqlite-writer-gate) against `9ce2a740`. Keep worker behind Node until R2-4 and R2-5. [#144](https://github.com/Midwayne/codeberg/pull/144) on develop, awaiting review |
| R2-4a | Freeze admission and retry behavior | Packaged chat routes | Race identical requests and conflicting ids, disconnect and retry across restart. Verify one journal, tool outcomes and cursor replay. | [~] Codex · [admission race](benchmarks/daemon-runtime/R2-4/README.md#concurrent-admission) against `e5336ae2`. [#145](https://github.com/Midwayne/codeberg/pull/145) on develop, awaiting review |
| R2-4b | Verify shared message integrity | Run journal history | Reject a modified shared message or invalid digest before restoring history. Keep legacy inline records readable. | [~] Codex · [shared message integrity](benchmarks/daemon-runtime/R2-4/README.md#shared-message-integrity) against `3a0852f9`. [#146](https://github.com/Midwayne/codeberg/pull/146) on develop, awaiting review |
| R2-4c | Probe journal sync and checkpoint interruption | Run journal and recovery | Stop the disposable agent before and after sync, during tool events and around checkpoint writes. Acknowledged chunks survive and completed tools never run twice. | [~] Codex · [process exit around sync](benchmarks/daemon-runtime/R2-4/README.md#process-exit-around-sync) against `8cb9c4c7`. [#147](https://github.com/Midwayne/codeberg/pull/147) on develop, awaiting review |
| R2-4d | Verify external payloads and cursors | Worker payloads and stream replay | Compare payload digests and replay boundaries, including incomplete lines and corruption. | [~] Codex · [external results and torn lines](benchmarks/daemon-runtime/R2-4/README.md#external-results-and-torn-lines) against `28fc7103`. [#148](https://github.com/Midwayne/codeberg/pull/148) on develop, awaiting review |
| R2-4e1 | Compare settled run cursors in Rust | Read-only journal reader | Preserve opaque chunks, count only published events, reject unsettled journals, missing runs, invalid cursors and torn lines. Compare against R2-4d. | [~] Codex · [settled cursor comparison](benchmarks/daemon-runtime/R2-4/README.md#settled-cursor-comparison) against `a9ce6b96`. [#149](https://github.com/Midwayne/codeberg/pull/149) on develop, awaiting review |
| R2-4e2 | Verify tool references in settled replay | Read-only journal reader | Verify external payload bytes and bounds, reject corruption and links, compare actual recovered runs. | [~] Codex · [output verification](benchmarks/daemon-runtime/R2-4/README.md#referenced-output-verification) against `4c517335`. [#150](https://github.com/Midwayne/codeberg/pull/150) on develop, awaiting review |
| R2-4e3a | Compare settled retry identity in Rust | Isolated journal checkpoints | Match run selection and fingerprint for identical, changed and compact requests. Keep exact agent serialization. Never admit from a missing or stale record. | [~] Codex · [settled retry identity](benchmarks/daemon-runtime/R2-4/README.md#settled-retry-identity) against `d0aa0a12`. [#151](https://github.com/Midwayne/codeberg/pull/151) on develop, awaiting review |
| R2-4e3b | Measure first answer and busy admission | Packaged stacks | Compare five alternating launch pairs, warm answers and due jobs under concurrent requests. Separate measurement noise from migration effects. | [~] Codex · [admission measurements](benchmarks/daemon-runtime/R2-4/timing/README.md) against `401f783d`. [#152](https://github.com/Midwayne/codeberg/pull/152) on develop, awaiting review |
| R2-4e3c | Gate admission and journal ownership | Project runtime, runs and daemon | Require R2-4a–d and R2-4e comparisons, one project owner and previous-reader rollback. Keep live requests together until the replacement owns recovery and active subscriptions. | [!] Codex · [admission ownership](benchmarks/daemon-runtime/R2-4/README.md#admission-ownership-and-rollback) against `55590eed`. Retain Node until recovery and active subscription ownership move together. [#153](https://github.com/Midwayne/codeberg/pull/153) on develop, awaiting review |
| R2-5a | Probe recovery around snapshot publication | Project initialization and run snapshots | Stop before and after terminal publication. Verify missing and stale markers, timestamp stability and first conflicting edit after restart. | [~] Codex · [terminal JSON snapshots](benchmarks/daemon-runtime/R2-5/README.md#terminal-json-snapshots) against `d1a3bf8d`. [#154](https://github.com/Midwayne/codeberg/pull/154) on develop, awaiting review |
| R2-5b | Compare JSON recovery selection in Rust | Read-only sidecar identity and journal references | Reuse verified snapshots. Require recovery when the recorded file identity or run no longer matches. Compare the selected runs with the actual owner. | [~] Codex · [JSON recovery selection](benchmarks/daemon-runtime/R2-5/README.md#json-recovery-selection) against `e7374900`. Awaiting review |
| R2-5c | Compare SQLite recovery selection in Rust | Worker session metadata | Require a journal check for linked runs without a trusted saved marker. Compare with the existing worker and handle missing records. | [ ] Next |
| R2-5d | Measure legacy upgrade and warm restart separately | Release recovery harness | Measure first and subsequent launches on isolated legacy and current snapshots, with read counts and transcript comparisons. | [ ] |
| R2-5e | Gate project recovery and revisit R2-3 and R2-4 writers | Session and run runtime | Require transcript and timestamp parity, active admission exclusion, verified rollback and measured benefit before changing ownership. | [ ] |

## R3 — idle work and remaining local operations

Use the R0 inventory to split each family into reviewable changes. Finish
R2 admission before transferring any job that can create a run.

| ID | Change | Where | Verify with | Status |
|---|---|---|---|---|
| R3-1 | Reuse daemon sampling and move usage aggregation and retention | `backend/src/api/resources/`, `web/resource-monitor/`, `web/usage/` | Reconcile totals, time windows and cleanup after restart. No duplicate samplers. Compare ten-minute CPU, wakeups and retained memory. | [ ] |
| R3-2 | Move queue discovery, schedules, retries and background job state | `web/projects/scheduled.ts`, `web/schedules/`, `web/background/` | Keep probes bounded. Test no tabs, sleep/wake, overdue jobs, time changes, deletion, competing launches and a crash after dispatch. Record lateness and duplicate effects. | [ ] |
| R3-3 | Move deterministic discovery, source reads and local configuration | `web/extensions/`, `web/source-route.ts`, `core/context/`, `web/tools/` | Match root precedence, ignore rules, symlink boundaries, permissions and cancellation. Reuse watchers. Opening settings must not launch an external tool. | [ ] |
| R3-4 | Separate local data from generation in canvas, themes, knowledge, learning and evaluation | `web/canvas/`, `web/themes/`, `web/learning/`, `core/learning/` | Compare saved state, review queues, exports and disabled capture. Count worker starts for viewing versus generating. Keep knowledge and training data separate. | [ ] |
| R3-5a | Preserve native directory actions | `web/config-directory.ts`, `web/projects/catalog.ts`, `backend/src/projects/picker.rs` | Verify config opening, folder selection, missing desktop helpers, cancellation and origin checks on the private listener. | [ ] |
| R3-5b | Move launcher control clients | `web/update/`, `web/launcher-controls.ts`, `web/tools/settings.ts` | Exercise update status, check, restart and search enable/disable. Keep tokens out of browser responses and descendant environments. | [ ] |
| R3-5c | Audit remaining browser operations | `web/server/routes.ts`, [inventory](daemon-runtime-inventory.md) | Replay commands, configuration and all remaining routes. Account for new handlers and verify fallback before removing the proxy. | [ ] |

## R4 — start the agent on demand

Prototype the channel after R0. Enable lazy startup only after R1–R3 can
serve all local operations independently.

| ID | Change | Where | Verify with | Status |
|---|---|---|---|---|
| R4-1 | Extract a Node execution entry point with no browser listener | `agent/src/web/runtime/`, `agent/src/web/runs/execution.ts`, `agent/tsup.config.ts` | Replay demo, provider errors, tool calls, subagents and cancellation through a versioned private channel. Bound message size and in-flight work. Preserve the standalone CLI. | [ ] |
| R4-2 | Supervise startup, failure and exit | Rust runtime, `launcher/internal/run/` | Concurrent first requests share startup within the chosen isolation boundary. Enforce startup timeout, bounded restarts and explicit cancellation. No orphan workers, leaked secrets or duplicated requests. | [ ] |
| R4-3 | Route agent operations to the child and remove eager Node startup under opt-in | Launcher, daemon web routes, schedule dispatcher | Process traces show zero Node starts through browsing, settings and local search with no due work. A prompt or due job starts execution. Measure cold first token and warm follow-up. | [ ] |
| R4-4 | Reclaim idle workers | Supervisor, active runs, tool and job lifecycles | Drain outstanding work before exit. Race shutdown with a new prompt, reconnect and scheduled wake. Compare memory reclaimed against next-token delay before choosing an idle timeout. | [ ] |

## R5 — rollout and removal

| ID | Change | Where | Done when | Status |
|---|---|---|---|---|
| R5-1 | Ship an opt-in packaged build | Installer, launcher, CI, in-app docs | Test Linux and macOS upgrades, supported Node versions, JSON, SQLite, disabled acceleration and standalone operation. Rehearse rollback on copies. | [ ] |
| R5-2 | Change the default in its own PR | Launcher and release docs | Publish the full comparison against the original baseline and current parent. All local journeys pass without Node, foreground latency and recovery gates pass, rollback remains available. | [ ] |
| R5-3 | Retire redundant paths individually | Old routes, workers, switches and docs | Record compatibility window and removal decision. Remaining supported versions and CLI have a tested path. No unused listeners, duplicate writers or undocumented fallback remain. | [ ] |

## Measurement protocol

Use the [existing harness](../scripts/perf/) for daemon and agent replay.
R0-2 adds the missing browser and process measurements. Store sanitized
results under `docs/benchmarks/daemon-runtime/<ID>/<trial-set>/` with the
command, parent and candidate revisions, build flags, OS, hardware, runtime
versions, fixture seed, cache state, raw samples and output equality checks.
Until the harness lands, attach equivalent replay instructions to the PR.
Use synthetic data only. Exclude tokens, prompts, real paths and transcripts.

| Journey | Start and finish | Guard against |
|---|---|---|
| Launch | Launcher exec → daemon healthy → HTML → first paint → first visible saved row or usable empty state → successful open of a chat | A splash screen hiding blocked input. Verify title, count and selected project. |
| First answer | Submit → worker ready → first streamed token → durable completion. Also time launcher exec → first token. Repeat with a warm worker and after idle exit. | Moving latency to the first prompt. Use a deterministic local provider and report provider delay separately. |
| Browse and edit | Open, page, search, rename, pin, archive, switch projects and delete during indexing | Compare returned data, order, disk reads, bytes over IPC and concurrent search latency. |
| Idle and busy | Ten minutes each with a visible tab, hidden tab and no tabs, then concurrent runs and a due job | Record CPU-seconds, wakeups, peak and steady memory, child count and queue lateness. Include daemon, launcher, Node and helpers individually and together. Report browser separately and flag shared RSS double counting. |

- Run release builds on the same host. Alternate parent and candidate for
  five pairs. Report medians, spread and failures. Use a longer repeated
  workload for tail percentiles. Measure first install, first legacy upgrade,
  warm restart and cold caches separately. Never average those paths together.
- Include an empty home, 90 chats × 51 inputs, 500 × 201 and 1,000 × 51,
  10,000 projects, large attachments and missing metadata. Exercise vectors
  on and off, indexing in progress, JSON and SQLite. Use disposable copies
  of identical fixtures. Run the relevant subset per change and the full
  matrix before changing defaults.
- Constrain CPU and memory and throttle the browser. Label simulations.
  Inject slow disk, full disk, delayed daemon and provider responses,
  dropped connections before admission and mid-stream, worker death and
  corrupt records. Check error messages, bounded retries, cancellation,
  restart recovery and whether any user action was repeated.
- Before changing code, record the primary metric and tolerable regression
  for first answer, search, idle resources and job delay using R0-2 noise.
  Block rollout for data loss, cross-project access, duplicate effects or
  unexplained regressions. If the simpler TS version wins, retain it and
  record the architectural dependency still outstanding.

## Rollback

1. Disable the candidate path for new work. Stop admission and queue claims,
   drain active streams and writes or persist their interrupted state.
2. Confirm the old and new owners cannot both hold the port, store or queue.
   Release ownership, restart the last compatible stack and verify the
   catalog, chat counts, pending jobs and final acknowledged stream cursor.
3. After an uncertain write, look up its durable request ID and revision
   before deciding what remains. Never retry by switching writers. Preserve
   the existing store format. SQLite requires explicit offline export before
   a JSON-only downgrade. Require a tested backup and restore procedure
   before any future format migration.
4. Append a rollback entry with the failed scenario, affected versions,
   recovery checks and next safe action. Keep the failed evidence.

## Evidence

These earlier results explain the workloads. They predate this migration.
R0-2 must measure its own parent. Ratios from different rows cannot be added.

| Prior work | Measured boundary | Result and limitation |
|---|---|---|
| [#79](https://github.com/Midwayne/codeberg/pull/79) | Listening → first HTML, 10,000 projects | 942 → 82 ms. Preserve bounded queue discovery. |
| [#80](https://github.com/Midwayne/codeberg/pull/80) | Launcher → chat list response, 500 long JSON chats | 17.243 → 1.509 s on repeat startup. First verification took 29.834 s. |
| [#81](https://github.com/Midwayne/codeberg/pull/81) | Isolated sidebar mount and layout, 1,000 chats, 3× CPU slowdown | 12.157 → 0.835 s. Browser rendering remains a separate cost. |
| [#82](https://github.com/Midwayne/codeberg/pull/82) | Launcher → visible history, 1,000 JSON chats | 4.229 → 3.617 s with demo provider and vectors off. No daemon migration or idle memory claim. |

## Change log

Append one row per change, including experiments that did not ship.
For a split item, use the same ID in the phase table, PR and artifact path.
Put the current owner and next action in the active row. Use `n/a` with a
reason for non-runtime changes. Leave historical rows intact.

| ID and state | Owner, PR or revision | Claim and scope | Parent → candidate, trials and evidence | Tests and failures | Win / risk | Decision, rollback and next action |
|---|---|---|---|---|---|---|
| Plan | Planning pass on `2fbd4d6` | Record current ownership and ordered migration | n/a, documentation only | Local links, IDs and table structure verified | n/a | No runtime change. Start R0-1. |
| R0-1 [~] | Codex · runtime `cf2409b0` | [Map](daemon-runtime-inventory.md) startup, handlers, timers and child authority | Same runtime, [one synthetic capture and replay](benchmarks/daemon-runtime/R0-1/demo/README.md) | Route checks and live replay passed after callback and dialog fixes | Win n/a, low risk, tooling only | Review and merge. Revert docs and trace tools together. Next R0-2 |
| R0-2a [~] | Codex · runtime `d01254b0` | Measure launch and two answers on unchanged builds | [5 pairs, 90 × 51 JSON](benchmarks/daemon-runtime/R0-2a/unchanged/README.md). Median absolute differences 436 ms to row and 57 ms submit to first text | 10 launches, 20 replies, unit checks and R0-1 replay passed. Fixed Playwright cleanup warnings | Win n/a, tooling only. High timing variance | Review and merge. Revert harness change to roll back. Next R0-2b |
| R0-2b [~] | Codex · runtime `26c453a7` | Browse and edit under indexing load | [5 unchanged pairs](benchmarks/daemon-runtime/R0-2b/unchanged/README.md), 491 searches | Passed after adding a searchable fixture function. Both projects isolated | Win n/a, tooling only. Browser body bytes exclude private pipes | Review and merge. Revert browse extension to roll back. Next R0-2c |
| R0-2c [~] | Codex · runtime `1c081739` | Idle process tree and due job | [Short smoke](benchmarks/daemon-runtime/R0-2c/smoke/README.md) with two overlapping streams, admission 4560 ms late | Visibility and overlap checks corrected. Eight tests passed | Win n/a, short samples only | Record full idle phases. Revert process harness to roll back. Next R0-2d |
| R0-2d [~] | Codex · runtime `a49a6e4a` | Check storage and scale variants | [11 unchanged pairs](benchmarks/daemon-runtime/R0-2d/matrix/README.md) | 22 checks and ten unit tests passed | Win n/a, overlapping smoke runs only | Revert history extension to roll back. Next R0-2e |
| R0-2e [~] | Codex · runtime `7805830c` | Failure replay on isolated homes | [One run after reconnect and restart](benchmarks/daemon-runtime/R0-2e/replay/README.md) | Fixed Node probe preload, live replays and 11 tests passed | Win n/a, simulated I/O only | Revert fault harness to roll back. Next R0-3 |
| R0-3 [~] | Codex · runtime `91fd5203` | Freeze observable browser and pipe behavior | [Replay](../backend/docs/agent-worker.md#replay-the-migration-contract) | Fixed fixture argument collision, live replay and 13 tests passed | Win n/a, demo only | Revert fixtures to roll back. Next R0-4 |
| R0-4a [~] | Codex · parent `d9ee3003` | Report actionable worker failures without probe output | Malformed and failing probes leaked output before, both rejected safely now | make agent-check passed (2244 passed, 23 skipped), contract replay passed after restoring missing checkout markers | Win n/a, low risk, no retries added | Revert worker diagnostics to roll back. Next R0-4b |
| R0-4b [~] | Codex · runtime `0ed4c2ba` | Prove launcher rollback paths | [5 scenarios](../backend/docs/agent-worker.md#startup-and-rollback-replay) | Corrected fixture setup, zombie opener and expected 503. All passed, including port ownership | Win n/a, simulated older probe | Revert replay only. Next R1-1a |
| R1-1a [~] | Codex · parent `35f55329` | Add private socket option, default unchanged | [Contract, smoke and comparison gates](benchmarks/daemon-runtime/R1-1/README.md) | Extracted startup helper after lint failure. Lint, typecheck, 3 listener tests and direct replay passed. make agent-check passed (2247 passed, 23 skipped) | Win unknown, risk low while unselected | Omit private argument to roll back. Next R1-1b |
| R1-1b [~] | Codex · parent `8467cd77` | Optional Rust loopback listener, private forwarding | [Live replay](benchmarks/daemon-runtime/R1-1/README.md#rust-listener) | Initial compile failed before router implementation. make check passed twice, 124 passed and 1 ignored on final run | Win unknown, risk medium until assembled | Omit listener arguments to roll back. Next R1-1c |
| R1-1c [~] | Codex · parent `cc72fdd2` | Select compatible listeners, default Node | [Two sets of five pairs](benchmarks/daemon-runtime/R1-1/README.md#timing-results) | make launcher-check, 31 docs tests and contract passed. Rollback passed after waiting for title commit | No measured win, medium risk. Repeat submit-to-first-text +53.1 ms | Set CODEBERG_WEB_RUNTIME=node and restart. Next R1-2a |
| R1-2a [~] | Codex · parent `550cb75d` | Serve explicit UI directory in Rust | [Chromium, no Node or model](benchmarks/daemon-runtime/R1-2/README.md) | Both new tests failed with 503 before implementation. make check passed (126 passed, 1 ignored), guide navigation passed | Win unknown, medium risk under opt-in | Unset the explicit root to resume forwarding. Next R1-2b |
| R1-2b [~] | Codex · parent `98041d39` | Supply the installed UI directory | [Five pairs](benchmarks/daemon-runtime/R1-2/README.md#launcher-verification) | Default root timed out before change. make launcher-check, make agent-check, 31 docs tests, root checks, contract and rollback passed | Win unknown, first paint +13.49 ms, medium risk | Switch to node and restart. Next R1-3a |
| R1-3a [~] | Codex · parent `9c900bf1` | Reconcile Node selections on private catalog changes | [HTTP replay tests](../agent/src/web/projects/generation.test.ts) | Two-tab test failed on old default, both focused tests passed. make agent-check passed (2249 passed, 23 skipped) | Win unknown, inactive until negotiated | Omit --local-projects-v1. Next R1-3b |
| R1-3b [~] | Codex · parent `58c69dd7` | Browser catalog from the active registry | [Route and generation checks](../backend/src/web/catalog_test.rs) | Initial compile failed on missing registry. make check passed (128 passed, 1 ignored). Live two-project catalog read before Node and contract replay passed | Win unknown, inactive until negotiated | Omit --local-projects-v1. Next R1-3c |
| R1-3c [~] | Codex · parent `9902b4d7` | Resolve selected status in Rust, retain Node deletion checks | [Status replay](../backend/src/web/status_test.rs) | Initial 503 instead of 404. make check passed (130 passed, 1 ignored). Live independent reads before Node and browser contract passed | Win unknown, medium risk | Omit --local-projects-v1. Next R1-3d |
| R1-3d [~] | Codex · parent `082b9e06` | Negotiate local registry only for compatible stacks | [Launcher and restart verification](benchmarks/daemon-runtime/R1-3/README.md) | make launcher-check, 54 agent tests and project replay passed. One shell exit, nine immediate retries passed | Win unknown, medium risk, keep opt-in | Set CODEBERG_WEB_RUNTIME=node. Next R1-4a |
| R0-2c follow-up [~] | Codex · runtime `d01254b0`, harness `26365f81` | Complete idle baseline | [390 observations](benchmarks/daemon-runtime/R0-2c/full/README.md) | First run interrupted during closed phase. All phases and three journals passed on retry, admission 4945 ms late | Win n/a, concurrent host load | Revert data only. Next R1-4a, worker checks at R4 |
| R1-4a [~] | Codex · parent `4b88446e` | Retain private extensions and omitted roles during atomic saves | [Tests](../agent/src/web/model-selection/settings.test.ts) | Both regressions failed first. Fixed decision type narrowing. make agent-check passed, 2251 passed and 23 skipped | Win unknown, low risk. Explicit reset clears the selection | Revert persistence change. Next R1-4b |
| R1-4b [~] | Codex · parent `62423cba` | Match setup and model reads with safe parse errors | [Replay](../scripts/perf/runtime_setup.py) | YAML and JSON exposed snippets. Mixed catalog masked corrupt settings. Regressions and packaged replay passed after fixes. make agent-check passed, 2253 passed and 23 skipped | Win unknown, low risk. Synthetic credentials only | Revert diagnostics and replay together. Next R1-4c1 |
| R1-4c1 [~] | Codex · parent `69c15660` | Answer empty setup without Node | [Flag and fallback tests](../backend/src/web/setup_test.rs) | Parent rejected flag and paused launch timed out. Corrected isolated build inputs and header import. make check passed, 131 passed and 1 ignored. Packaged flag replay passed | Win unknown, low risk behind explicit flag | Omit flag. Next R1-4c2 |
| R1-4c2 [~] | Codex · parent `1c919d81` | Negotiate empty setup only with a compatible daemon | [Five pairs](benchmarks/daemon-runtime/R1-4/README.md) | Launcher check, five paused reads, override, current and older daemon setup, shell and rollback passed | Win unknown for full startup, low risk behind opt-in | Restart in Node mode. Next R1-4c3 |
| R1-4c3a [~] | Codex · parent `4f0c152a` | Match saved role resolution in Rust | [Direct Node fixture](../backend/tests/fixtures/model-settings.json) | Two identical captures. New resolver passed defaults and three saved documents. make check passed, 132 passed and 1 ignored | Win unknown, low risk. Replay only | Revert resolver and fixture. Next R1-4c3b |
| R1-4c3b [~] | Codex · parent `aa21f252` | Share provider-filtered defaults without saved fields | [Publication test](../agent/src/web/model-selection/publish.test.ts) | 72 focused tests. make agent-check passed with 2254 passed and 23 skipped. Verified private mode and digest | Win unknown, low risk, dormant without flags | Omit catalog flag. Next R1-4c3c |
| R1-4c3c [~] | Codex · parent `0009488f` | Read fresh model choices after project admission | [Route tests](../backend/src/web/models_test.rs) | Old daemon rejected flag. make check passed, 133 passed and 1 ignored. Verified edits, malformed choices, deletion guard and source change | Win unknown, medium risk. Fallback on uncertainty | Omit catalog flag. Next R1-4c3d |
| R1-4c3d [~] | Codex · parent `0f383ca8` | Negotiate aligned local model reads | [20 launches](benchmarks/daemon-runtime/R1-4/README.md#first-configured-model-read) | Parent lacked snapshot. Launcher check, paused reads, YAML edits, write, cleanup, rollback and projects passed | Small request win vs early TypeScript dispatch, overall unknown. Medium risk, opt-in | Restart in Node mode. Next R1-4d |
| R1-4d1 [~] | Codex · parent `11c6248a` | Freeze the single-writer contract | [Packaged replay](../scripts/perf/runtime_model_writes.py) | Concurrent saves, read sampling, rejected writes, repair, reset and restart matched across both listeners | Win n/a, disposable data only | Revert replay. Next R1-4d2 |
| R1-4d2 [~] | Codex · parent `67cf408b` | Publish one revision at a fixed path | [Writer tests](../backend/src/web/writer_test.rs) | Competing commits, corrupt predecessor, symlink, private-only smoke and clean shutdown passed. make check passed with 135 passed and 1 ignored | Win unknown, medium risk. External editors remain uncoordinated | Omit writer flag. Next R1-4d3 |
| R1-4d3 [~] | Codex · parent `a92bd67c` | Send one validated revision to the selected writer | [Transport and startup](../agent/src/web/listener.test.ts) | Lost acknowledgement, conflict and misordered options covered. Agent tests passed with 2256 passed and 23 skipped | Win unknown, medium risk. Reload after uncertain outcomes | Omit the writer option on both processes. Next R1-4d4 |
| R1-4d4 [~] | Codex · parent `83a0e338` | Negotiate one writer | [Packaged failure and restart](../scripts/perf/runtime_writer_failure.py) | Parent lacked socket. Launcher checks and seven replays passed, including lost writer, concurrent edits, direct restart, projects and shell | Win unknown, medium risk. 1 MiB private commit limit. Keep opt-in | Restart in Node mode. Next R2-1a |
| R2-1a [~] | Codex · parent `eff8a121` | Freeze first, warm and restarted sidebar responses | [Captured rows](../backend/tests/fixtures/sidebar-rows.json) | JSON and explicitly migrated SQLite returned identical five rows across two captures, including flags and ties | Win n/a, synthetic data | Revert fixture and replay. Next R2-1b |
| R2-1b [~] | Codex · parent `c6203bd9` | Match JSON sidebar rows with serial fallback | [Reader tests](../backend/tests/sidebar.rs) | Three sidebar tests passed including identity, tie order and links. make check passed, 138 passed and 1 ignored | Win unknown, read-only comparison. Peak memory pending | Revert reader. Next R2-1c |
| R2-1c [~] | Codex · parent `9a646b00` | Reuse the worker query for SQLite | [Comparison harness](../backend/examples/sidebar_compare.rs) | Both stores matched Node before startup and after restart. Five native tests passed. make check passed with 139 passed and 1 ignored | Win unknown, comparison only, WAL side files possible | Revert query extraction and comparator. Next R2-1d |
| R2-1d1 [~] | Codex · parent `6d181293` | Bound launch noise before testing list alternatives | [30 opens](benchmarks/daemon-runtime/R2-1/noise/) | 14 harness tests passed. No failed launches | Win n/a, shared RSS may count twice, brief peaks may be missed | Omit --peak-rss. Next R2-1d2 |
| R2-1d2 [~] | Codex · parent `b6c62b05` | Compare list changes behind project checks | [50 opens](benchmarks/daemon-runtime/R2-1/README.md#isolated-list-comparison) | Parsed rows matched after object-key diff. Metadata tests passed 3/3 unchanged, 1/3 Rust, 2/3 TS | Reject both patches. TS first JSON −310.37 ms but missing sidecar. Rust first JSON open +189.32 ms, noisy | No production change. Next R2-1d3 |
| R2-1d3 [-] | Codex · parent `91f03632` | Reject pre-recovery list dispatch | [Recovery probe](benchmarks/daemon-runtime/R2-1/README.md#recovery-gate) | Six cases passed, negative control detected missing journal. Early read returned one turn instead of two | Win unproven, high stale-history risk. Revisit after R2-5 | No route switched. Next R2-2a |
| R2-2a [~] | Codex · parent `97abb6cc` | Pin HTTP pages and limits | [Packaged replay](benchmarks/daemon-runtime/R2-2/README.md#browser-pages) | Four store/listener cases passed, incorrect cap detected, 14 harness tests passed | Win n/a, synthetic payloads only | Revert replay. Next R2-2b |
| R2-2b [~] | Codex · parent `7466855c` | Skip unselected JSON values while preserving page metadata | [Comparison](benchmarks/daemon-runtime/R2-2/README.md#stored-json-pages) | Both listener replays, 14 harness tests and make check passed (141 passed, macOS CoreML ignored) | Win unknown, full scan and selected-value depth limit, no blob restoration | Revert comparison and shared file extraction. Next R2-2c |
| R2-2c [~] | Codex · parent `d3ed2ace` | Share transactional SQLite selection | [Pages and worker](benchmarks/daemon-runtime/R2-2/README.md#stored-sqlite-pages) | Four packaged cases and sidebar matched, 5 native and 14 harness tests passed, make check 142 passed and macOS CoreML ignored | Win unknown, WAL side files possible | Revert SQL extraction and comparison. Next R2-2d1 |
| R2-2d1 [~] | Codex · parent `15a1799b` | Capture attachment pages and missing content | [Packaged replay](benchmarks/daemon-runtime/R2-2/README.md#attachment-pages) | Four combinations passed, sibling text negative control failed as intended, 14 harness tests passed | Win n/a, SQLite migration requires complete sources | Revert replay. Next R2-2d2 |
| R2-2d2 [~] | Codex · parent `41c63179` | Resolve selected JSON blobs under the open chat directory | [Attachment comparisons](benchmarks/daemon-runtime/R2-2/README.md#selected-blob-restoration) | Linked path and second page failed before implementation. Both stores and listeners matched after. 14 harness and 143 Rust tests passed, macOS CoreML ignored | Win unknown, unreadable files can differ, large selected strings | Revert restoration. Next R2-2e1 |
| R2-2e1 [~] | Codex · parent `5d9ddb8a` | Freeze search order and Unicode windows | [Packaged search](benchmarks/daemon-runtime/R2-2/README.md#search-contract) | Initial fixture ids corrected, including page pin. Four search and page combinations and 14 harness tests passed | Win n/a, synthetic and default locale | Revert replay. Next R2-2e2 |
| R2-2e2 [~] | Codex · parent `22a8fe7c` | Match conversational messages with browser offsets | [Message matcher](benchmarks/daemon-runtime/R2-2/README.md#message-matching) | 42 direct matches and 3 declined split surrogates. Packaged replay, 2 matcher, 14 harness and 145 Rust tests passed, macOS CoreML ignored | Win unknown, locale and lone surrogates require fallback | Revert matcher. Next R2-2e3 |
| R2-2e3 [~] | Codex · parent `4601e8fa` | Compare ordered JSON search including spilled text | [Search replay](benchmarks/daemon-runtime/R2-2/README.md#json-chat-search) | Prior executable hit EOF, rebuilt reader matched eight cases including 101-hit boundary. 146 Rust, 14 harness, 2 matcher tests passed, CoreML ignored | Win unknown, one full chat and no snapshot across files | Revert comparison. Next R2-2e4 |
| R2-2e4 [~] | Codex · parent `e2345ffc` | Reuse worker candidate selection in one read transaction | [SQLite search](benchmarks/daemon-runtime/R2-2/README.md#sqlite-chat-search) | Eight search results and page and sidebar replays matched, 147 Rust tests passed, CoreML ignored. 5 native, 2 matcher and 14 harness tests passed | Win unknown, long reads can prolong WAL retention | Revert comparison and extraction. Next R2-2f1 |
| R2-2f1 [~] | Codex · parent `ca1ae575` | Capture pinned results with empty and filtered searches | [Scoped replay](benchmarks/daemon-runtime/R2-2/README.md#pinned-search-contract) | Four combinations passed, missing synthetic pin detected. 10 agent and 14 harness tests passed | Win n/a, synthetic data | Revert fixture extension. Next R2-2f2 |
| R2-2f2 [~] | Codex · parent `3240b542` | Filter chats before fetching messages | [Scope replay](benchmarks/daemon-runtime/R2-2/README.md#pinned-chat-comparison) | Both stores matched, 15 agent, 14 harness and 147 Rust tests passed, CoreML ignored | Win unknown, missing JSON metadata can require a scan | Revert scope comparison. Next R2-2f3 |
| R2-2f3 [~] | Codex · parent `b8d85903` | Compare pinned messages with private pin selection | [Scope replay](benchmarks/daemon-runtime/R2-2/README.md#pinned-message-comparison) | Both stores and listeners matched 15 searches and sidebar. 148 Rust tests passed, CoreML ignored. 15 agent and 14 harness tests passed | Win unknown, assumes stable metadata and valid UTF-16 windows | Revert comparison. Next R2-2g1 |
| R2-2g1 [~] | Codex · parent `64d793eb` | Bound paging and search noise during indexing | [Ten trials](benchmarks/daemon-runtime/R2-2/unchanged/) | All passed, 818 overlapping code searches. Median absolute page and search differences 1.7 and 19.1 ms | Win n/a, uncontrolled cache and variable load | Revert evidence. Next R2-2g2 |
| R2-2g2 [~] | Codex · parent `e41840d4` | Compare isolated page and search readers under indexing | [30 journeys](benchmarks/daemon-runtime/R2-2/README.md#isolated-browsing-comparison) | All passed along with packaged fixtures and 14 harness tests. Page +8.4 ms, search −50.8 ms then −34.25 ms alone | Reject page regression. Search missed 38.2 ms screen on repeat. Synthetic subprocess only | No production change. Next R2-2g3 |
| R2-2g3 [-] | Codex · parent `0ee698ba` | Reject dispatch before project recovery | [Read rollback replay](benchmarks/daemon-runtime/R2-2/README.md#read-dispatch-gate) | 12 successful recovery and rollback cases. Both direct operations were stale beforehand. Hidden journal detected. 14 harness tests passed | High stale data risk, no approved timing win | Keep Node. Next R2-3a |
| R2-3a1 [~] | Codex · parent `a1169652` | Preserve simultaneous saves, titles and flags across restart | [HTTP races](benchmarks/daemon-runtime/R2-3/README.md#concurrent-browser-edits) | Eight restarts passed across two stacks. Lost rename detected, 14 harness tests passed | Win n/a, request order varies | Revert replay. Next R2-3a2 |
| R2-3a2 [~] | Codex · parent `f9cf9b56` | Check the v2.1.0 reader on edited copies | [Rollback probe](benchmarks/daemon-runtime/R2-3/README.md#tagged-reader-rollback) | Raw SQLite failed. JSON and exported SQLite matched, source bytes preserved, four earlier-stack cases and 14 harness tests passed | Win n/a, tagged reader only, current dependencies | Revert replay and shared helpers. Next R2-3b |
| R2-3b [~] | Codex · parent `24956a31` | Exercise cleanup while writes and streams overlap | [Concurrency replay](benchmarks/daemon-runtime/R2-3/README.md#cleanup-during-writes) | Initial SQLite parity failed. Four baseline cases passed, 14 harness tests, agent-check 2256 passed and 23 skipped, guide opened without setup | Win n/a, preserve current JSON-only cleanup scope | Revert replay and guide. Next R2-3c1 |
| R2-3c1 [~] | Codex · parent `4f8d035f` | Keep dependent files after a failed unlink | [Failure replay](benchmarks/daemon-runtime/R2-3/README.md#failed-json-removal) | Parent lost attachments. Store regression, both listeners and agent checks passed | Correctness fix. Browser sessions still close first | Reverting restores the unsafe behavior. Next R2-3c2 |
| R2-3c2 [~] | Codex · parent `a63c8305` | Reject partial and stale replacements | [Storage faults](benchmarks/daemon-runtime/R2-3/README.md#failed-replacements-and-stale-revisions) | No-trigger control failed, 4 cases passed, worker replay and 14 harness tests passed | Simulated ENOSPC and SQL abort only | Revert harness. Next R2-3c3 |
| R2-3c3 [~] | Codex · parent `d6a36627` | Prevent resurrection after primary delete | [Agent exit](benchmarks/daemon-runtime/R2-3/README.md#interrupted-deletion) | Corrected proxy status to 503. Four cases, direct faults and 14 harness tests passed | Process exit only, ancillary cleanup remains best effort | Revert harness. Next R2-3d1 |
| R2-3d1 [~] | Codex · parent `8a9aed58` | Bound unchanged edit noise | [Edit pairs](benchmarks/daemon-runtime/R2-3/README.md#unchanged-edit-timing) | Dropped pin failed. Repeated after overlap. 40 sequences and rollback checks, 14 tests passed | High timing noise, no win claimed | Revert harness. Next R2-3d2 |
| R2-3d2 [!] | Codex · parent `65b6f58a` | Detect a bypassed JSON queue | [Publication replay](benchmarks/daemon-runtime/R2-3/README.md#json-writer-gate) | Queue bypass failed. Both listeners and 14 tests passed | High risk of lost updates before run recovery moves | Keep Node. Revert probe only. Next R2-3d3 |
| R2-3d3 [!] | Codex · parent `9ce2a740` | Preserve the gate through SQLite contention | [Lock and retry](benchmarks/daemon-runtime/R2-3/README.md#sqlite-writer-gate) | Unlocked control failed. Both listeners, export, restart and 14 tests passed | High risk from independent recovery and cleanup | Revert harness. Next R2-4a |
| R2-4a [~] | Codex · parent `e5336ae2` | One run and one tool call across duplicate clients and restart | [Admission replay](benchmarks/daemon-runtime/R2-4/README.md#concurrent-admission) | Identical retry returned 200. Four cases twice, browser and worker contracts and 14 tests passed | Demo tool only | Revert fixture. Next R2-4b |
| R2-4b [~] | Codex · parent `3a0852f9` | Validate referenced messages before recovery | [History integrity](benchmarks/daemon-runtime/R2-4/README.md#shared-message-integrity) | Three red tests, 86 focused tests passed. Agent checks 2260 passed, 23 skipped. Four recovery cases and guide passed | Damaged history can block the affected project until restored | Revert validation without changing disk format. Next R2-4c |
| R2-4c [~] | Codex · parent `8cb9c4c7` | Preserve acknowledged events across agent exit | [Exit replay](benchmarks/daemon-runtime/R2-4/README.md#process-exit-around-sync) | No-hook control failed. Twelve cases and 14 tests passed | Process loss only, no power failure claim | Revert harness. Next R2-4d |
| R2-4d [~] | Codex · parent `28fc7103` | Reject corrupt output and preserve complete cursor events | [Payload replay](benchmarks/daemon-runtime/R2-4/README.md#external-results-and-torn-lines) | Missing observations failed. Four cases and 14 harness tests passed | Existing recovery only | Revert replay. Next R2-4e1 |
| R2-4e1 [~] | Codex · parent `a9ce6b96` | Match settled cursor suffixes without mutating journals | [Rust comparison](benchmarks/daemon-runtime/R2-4/README.md#settled-cursor-comparison) | Fixed checkpoint truncation. Four cases and 14 harness tests passed. Rust 152 passed, one macOS skip | Comparison only. External tool corruption still undetected | Revert isolated reader. Next R2-4e2 |
| R2-4e2 [~] | Codex · parent `4c517335` | Decline damaged references even before the cursor | [External output checks](benchmarks/daemon-runtime/R2-4/README.md#referenced-output-verification) | Three red tests fixed. Four packaged cases, Rust 155 passed, one macOS skip and 14 harness tests passed | Conservative byte budget, offline only | Revert comparison. Next R2-4e3a |
| R2-4e3a [~] | Codex · parent `d0aa0a12` | Compare pre-expansion request bytes | [Retry comparison](benchmarks/daemon-runtime/R2-4/README.md#settled-retry-identity) | Fixed test lifetime. 20 decisions matched. Cursor regression, 14 harness and 157 Rust tests passed, one macOS skip | Agent serialization required | Revert comparison. Next R2-4e3b |
| R2-4e3b [~] | Codex · parent `401f783d` | Measure first answer and job delay under contention | [Five pairs each](benchmarks/daemon-runtime/R2-4/timing/README.md) | Incomplete control rejected. 20 browser answers, 30 busy runs, 14 tests passed | Proxy +51.1 ms paired median first text, jobs still seconds late, noisy samples | No routing change. Next R2-4e3c |
| R2-4e3c [!] | Codex · parent `55590eed` | Recover uncertain tool outcomes without re-execution | [Rollback](benchmarks/daemon-runtime/R2-4/README.md#admission-ownership-and-rollback) | Missing hook failed. 32 exit and restart cases, 14 tests passed | High risk of split live admission | Keep existing owner. Next R2-5a |
| R2-5a [~] | Codex · parent `d1a3bf8d` | Preserve terminal snapshots across conflicting edits and restart | [Snapshot exits](benchmarks/daemon-runtime/R2-5/README.md#terminal-json-snapshots) | Control missed exit. Six JSON cases and 14 tests passed | Process exit only | Revert replay. Next R2-5b |
| R2-5b [~] | Codex · parent `e7374900` | Select the same runs as the JSON recovery owner | [Marker comparison](benchmarks/daemon-runtime/R2-5/README.md#json-recovery-selection) | Skipped recovery control failed. 12 selections matched, 159 Rust tests, one macOS skip, 14 harness tests passed | Isolated snapshots only | Revert reader. Next R2-5c |

### Per-change handoff

Copy this block into the PR. Summarize it in the change log and link detailed
evidence. A reviewer should be able to reproduce or reverse the change
without reading the implementation thread.

```md
- ID, owner, parent SHA, tested SHA and PR
- Previous owner → new owner, affected routes and unchanged paths
- Claim, comparison, noise threshold and regression limits
- Reproduction command, fixture, raw samples and median deltas
- Startup, first answer, memory, CPU and correctness checks
- Tests run, skips, failures, retries and parity differences
- Rollout state, supported versions and tested rollback steps
- Win, risk, decision, unresolved blockers and next ID
```
