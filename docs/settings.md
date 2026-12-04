# Web settings and resource management

Open **Settings** from the web header. The dedicated screen includes **Appearance**, **Projects**, **Tools**, **MCP servers**,
**Skills**, **Learning**, **Canvas**, **Usage**, **Resource usage**, and **Free up resources**. The existing **Model settings**
dialog has its own separate button in the main web header.
Settings opens on **Appearance**. On desktop, section navigation sits beside the
content; on smaller screens it becomes a compact grid. Usage and cleanup are
loaded only when their section is opened. Failed resource requests show a
**Try again** action; failed cleanup previews disable selection until totals
are available.

## Optional browser delegation

Enable **Settings → Tools → Browser Use** to let the Codeberg agent call `browser_task`.
A separate Browser Use agent runs its own task loop in a local browser, returns a
result and visited URLs, and closes afterward by default. Set `keep_open=true` when
the user asks to retain it; the result includes `session_id`. Pass that ID for
follow-up tasks, which keep the session open unless `keep_open=false`.
`browser_sessions` lists retained sessions in the current chat and `browser_close`
closes one. Retained sessions keep tabs, temporary profiles, and session logins
until explicit close, chat/project deletion, disabling the feature, or shutdown.
They are not restored after restart and make no model calls while idle.
Codeberg waits for active Browser Use tasks without a wall-clock deadline or fixed
step limit and resumes its main agent when their results arrive. Main-agent model
requests retain their own timeout protection. Browser Use's own request timeouts,
failure handling, and provider limits still apply. **Stop** cancels active work.
The feature is off by default and starts no
worker while idle. Settings is also available on the screen before adding a project.

**Browser vision** is a separate off-by-default switch for screenshot access.
Changes apply to the next delegated task, including retained-session follow-ups.
The browser model must declare `inputs: [text, vision]` in `models.yml`, even when
screenshots are off. Unknown/text-only models cannot start browser sessions.

The integration requires uv and local Chrome/Chromium. First use installs Browser
Use 0.13.11 through uv, using a compatible installed Python (>=3.11, <4.0),
including versions later than 3.12. uv downloads Python only if no compatible
interpreter is available. It uses the selected chat model unless
`CODEBERG_BROWSER_MODEL=provider:model` is exported before startup. Browser model
calls are separate from the Usage totals. See the in-app
[Tools guide](../agent/web-ui/src/docs/content/tools.md#browser-use-delegation) for
supported providers, cancellation, temporary profiles, data handling, and limits.

`GET /api/settings/tools` includes `browserUse` and `browserVision`. `PUT` accepts partial Boolean
updates for `browserUse`, `browserVision`, and/or `webSearch`, preserving the other settings. Global
preferences are saved in `$CODEBERG_HOME/tool-settings.json`; old files without
`browserUse` or `browserVision` inherit their initial environment preferences. Turning Browser Use off
cancels current workers and blocks cached agents from starting another task.

## Model token usage

Open **Usage** to see model usage across **all projects** in this Codeberg home.
Choose **1d**, **7d**, **30d**, **MTD**, **Last month**, or a custom date range
(up to 366 days). Dates and daily buckets use UTC; both displayed dates are
inclusive. **Refresh** retrieves calls completed since the last load.

The view shows provider-reported input and output tokens, a daily chart, totals
by model, and request history with project attribution. **All** shows separate
**Chat** and **Learning** contributions under each token total. Choose **Chat**
or **Learning** to filter totals, charts, model breakdowns and request history.
Changing activity resets pagination while keeping the date range. Chat includes
conversation summarization; Learning includes background learning worker calls,
including knowledge jobs. These usage categories do not merge the distinct
Knowledge and Learning capabilities. Existing recorded history supports the split,
even when both activities use the same model.

The chart switches between input and output tokens and supports pointer and
keyboard inspection. On phones, models and requests become lists.
**Export CSV** downloads every matching call in the chosen activity and period,
including project, type, model, model key, input and output tokens, across all
history pages. A spend card adds catalog-priced cost and estimates calls
without prices at standard GPT-6 Luna rates, marked ≈, split by activity
(Chat, Learning, Decisions, Browser Use). Cache breakdowns and spend are
omitted from the CSV. No model pricing configuration is required. Providers that omit token
usage remain visible as **Not reported** in history; only reported counts
contribute to token totals.

Accounting starts with new calls after this update. It records each completed
provider call in browser chat, including tool-loop steps and history summaries,
and background learning calls, and each finished Browser Use task. It does not reconstruct unrecorded usage or include CLI
calls, external API usage, embeddings, subscriptions, taxes, or failed/aborted
calls for which the provider returned no final usage. Recorded usage is local accounting; the provider's invoice remains authoritative.

Records are appended to `$CODEBERG_HOME/usage/YYYY-MM.jsonl`, shared by project
runtimes. Prices are captured when each call starts; later pricing edits affect
future calls without rewriting historical estimates. Records contain no prompts,
responses or credentials. They survive server restarts, model changes and chat
cleanup; branching a chat does not duplicate its earlier spend. Recording failures
are logged and shown as incomplete totals until the server restarts.

The read-only API is `GET /api/settings/usage?start=YYYY-MM-DD&end=YYYY-MM-DD&page=1`.
The API's `end` is exclusive; pages contain 25 records, while totals cover the
whole filtered range. Add `kind=chat` or `kind=learning` to filter activity;
omitting it or using `kind=all` includes both. Invalid activity values return 400.
The JSON `kinds` field contains separate chat and learning totals for the matching
rows. Add `format=csv` to export the whole filtered range. Responses use `no-store`.

## Appearance

Built-in themes: **Graphite** (default) and **Porcelain** (clean dark and light
neutrals with a faint halo), **Midnight**, **Aurora**, **Snowfall**,
**Rainfall**, **Fireflies**, **Lanterns** (animated backdrops), and
**Parchment**, **Ember**, **Phosphor** (still textures with their own fonts).
Each option shows a preview; the radio group supports Tab and arrow-key navigation.

The selection applies immediately and is saved in this browser's local storage
under `codeberg.theme`; it is restored before React renders on reload. New
browsers and saved selections that no longer exist use **Graphite**; the removed
Light theme maps to **Porcelain** and Dark to **Graphite**. If local storage is
unavailable, switching still works for the current page.

**Create a theme** sends a description to `POST /api/themes/generate`, which asks
the current chat model for a theme as JSON. The web UI validates every field
before use (`lib/theme-normalize.ts`): unknown fields are dropped, numbers are
clamped, and text is moved to 4.5:1 contrast. Generated themes are kept under
`codeberg.custom-themes` (at most 12; a 13th is refused, never evicting one) and can be edited in place with undo.

A theme sets the palette (including `link`), heading, body, and code fonts,
text scale, corner radius, transition, a backdrop, and per-part styles for the
header, sidebar, composer, user message bubbles, and code blocks. Parts read
their own CSS tokens (`--header-bg`, `--sidebar-glass`, `--bubble-radius`, and
so on; see `lib/theme-tokens.ts` and `parts.css`; backdrops are in `backdrop.css`, `backdrop-scenes.css`, and `backdrop-layers.css`).

Backdrops draw behind the header, sidebar, and chat. A still veil keeps the
56rem conversation column quiet, and glass parts are tinted rather than blurred
over moving scenes to hold the frame rate. **Show backdrop** (`codeberg.backdrop`)
turns scenes off; reduced motion stops them.

## Learning

Learning settings apply to the selected project and save automatically. All
components default on, preserving existing behavior. **Enable learning** pauses
all collection, recall, and background jobs while retaining data and individual
choices. Re-enabling it resumes eligible queued work. A model request already
running may finish; changes to available chat tools apply on subsequent turns.

| Component | Controls | Token impact |
| --- | --- | --- |
| Codebase knowledge | Learn from solved answers; Use knowledge in chats; Automatic source refresh; Daily knowledge consolidation | Extraction and refresh call the learning model; recalled results add chat context |
| Learning history | Record chats and feedback; Use history in chats | Recording is local; recalled attempts add chat context |
| Dataset capture | Training review; Evaluations; individual example types | Extraction is local; enabled automatic evaluations call the chat and learning models |

Family switches pause all their subcomponents without clearing their selected
choices. For recall without background knowledge calls, leave **Codebase
knowledge** and **Use knowledge in chats** on, then turn off **Learn from solved
answers**, **Automatic source refresh**, and **Daily knowledge consolidation**. Similarly, historical recall can
stay on while **Record chats and feedback** is off. New knowledge and dataset
capture depend on recorded interactions; queued work from earlier recording can
continue independently. Feedback controls are hidden when recording is paused.
Previously retrieved content already in a conversation remains part of its history.

Expand **Knowledge categories** to select Services, Flows, Concepts, and
Debugging. Disabled categories are excluded from knowledge recall, refresh scans,
and generated artifacts. Expand **Example types** to independently capture Search
evidence, Solved answer, Better answer, Verifiable task, Incorrect result, and
Possible incorrect result. Turning off a type stops new candidate writes for it;
existing examples are kept. Training review controls new training approvals.
Evaluations controls held-out approvals and automatic background runs on reviewed
tasks. The runner uses the saved chat model for a fresh retrieval-backed answer and
the learning model for judging. Runs are queued after approval, model selection
changes, and startup reconciliation, with a two-minute scan for missed changes.
Unchanged completed runs are reused. Turning off Evaluations, Dataset capture, or
Enable learning pauses evaluation work; an in-flight model call may finish.
Read saved results under **Training → Evaluation results**. Evaluation calls appear
under learning usage; they do not train or update model weights.

Knowledge consolidation reports are generated manually in this section, with
optional daily proposals off by default. Review before/after notes, apply a
report, or undo its view. Original extraction records remain intact; stale
proposals cannot be applied. See
[knowledge consolidation](continuous-learning.md#knowledge-consolidation-dreaming).

Settings are stored atomically in `learning/settings.json` under the project's
configured data directory. Invalid patches are rejected before writing. A failed
save restores the previous switches and offers an error with retry guidance.
If the launcher sets `CODEBERG_LEARNING_USE=false`, the panel explains how to
re-enable the service and restart; browser settings cannot override that switch.

## Canvas

Enable the optional **local canvas** for the selected project. New chat turns get
native canvas tools. Each chat’s drawing appears inline automatically when the
agent draws. **Expand canvas** opens the same scene full-window for editing. Drawings persist locally when the
feature is disabled. See [shared local canvas](canvas.md) for storage, tools,
revision conflicts and offline behavior.

## Resource usage

Monitoring starts in the Go daemon before indexer bootstrap, even when the
settings screen is closed. The agent transports cached snapshots:

- **Codeberg CPU:** the change in cumulative CPU time of this instance's measured
  processes between samples, as a percentage of the machine's total CPU capacity.
  The detail also shows the one-core percentage (100% means one fully busy core).
  For example, one fully busy core on a 16-core machine is 6.25% total capacity.
  The first interval is shown as collecting, rather than a fabricated zero.
- **Codeberg memory:** summed resident memory (RSS) of those processes, shown in
  bytes and as a percentage of physical RAM. Other applications and general OS
  cache usage are excluded. Shared resident pages may be counted in more than one
  process, so this is a resident-memory sum rather than unique physical ownership.
- **Codeberg disk:** allocated file blocks for Codeberg's local stored data,
  including `CODEBERG_HOME` (default `~/.codeberg`), configured sessions/learning/
  logs, and external `CBERG_MODEL` / `CBERG_INDEX_PATH` files and index sidecars.
  Symlinks are not traversed and hardlinks are counted once. Other files on the
  disk, repository source checkouts, and remote vector databases are not counted.

The launcher supplies `CODEBERG_RESOURCE_ROOT_PID` to both services, allowing the daemon to follow
its managed process tree: launcher, web server, learning, daemon, indexer, embedding
workers, MCP servers, and managed search. Browsers and the sampling `ps` process
are excluded. An older launcher's parent process is also recognized by its executable
name. Standalone web servers register their PID with the local collector, so
their processes and workers are included alongside the daemon and indexer.
Remote daemon PIDs are never used locally.

The **Measured processes** table lists included PIDs, CPU, and resident memory,
and states the actual measurement scope. Python workers are labeled by component,
for example **Embedding worker — Qwen3/MLX** and **Web search — SearXNG**.
Labels are cached per process identity. Only fixed component/model-family names
are displayed; raw command arguments remain local to the collector.
Linux uses native `/proc` CPU counters
and resident pages; macOS uses one bounded `ps` call per interval. An unavailable
or older daemon uses a dedicated Node worker thread. Its synchronous filesystem
calls run on that private thread, outside both the chat event loop and its libuv
filesystem pool. Unsupported process-tree sampling is explicitly labeled web-only.

CPU and memory are sampled every **10 seconds** on an independent background loop.
Disk usage is refreshed every **five minutes**, after bootstrap, and after cleanup.
Disk scans are single-flight, cancellation-aware, and have a 30-second time budget;
cleanup notifications are coalesced with a short delay. Requests never initiate
or wait for a scan. A slow disk scan does not delay daemon CPU sampling or search.
History is bounded to **360 samples / one hour**, held by the collector, and resets
when that collector restarts. A web-server restart preserves daemon history.
Historical points contain aggregate usage; only `current` includes the PID table.
The browser fetches full history once, then requests only newer points using
`after=<timestamp>`. Polling pauses in hidden tabs, and chart geometry is reused
while inspecting hover values. The history charts offer
5-minute, 15-minute, and 1-hour views with auto-scaled axes. Hover or tap to show a
crosshair, the exact recorded value, and its timestamp. Focus a chart and use
arrow keys (or Home/End) to inspect samples from the keyboard. No additional
package dependencies or C-core instrumentation are required.

## Free up resources

Each category can be selected independently or combined with the others:

| Category | Files removed | Age used |
| --- | --- | --- |
| Saved chats | Browser sessions, including archived conversations; pinned chats are kept | Session `updatedAt` |
| Training data | Candidate, training, evaluation, and dismissed JSON examples | Newest extraction/review date across copies of the same example |
| Knowledge documents | Generated Markdown in services, flows, concepts, and debugging | Artifact `updated_at` |

Choose **7, 30, 90, or 365 days**, or **All ages**. Counts and reclaimable sizes
are previewed before deletion. **Delete selected data…** opens an explicit
confirmation. Only valid records with a known age are eligible; malformed files
and symlinks are skipped. Recently reviewed examples retain their candidate
copies too, so review state remains consistent.

Cleanup re-evaluates eligibility at execution time, so the final count can differ
from the preview. Chat age and pins are checked under the same per-session
serialization used for saves. Training cleanup shares the dataset promotion
lock. Derived-data cleanup pauses local learning scheduling, rejects queued or
active work, and updates knowledge source watches afterward. HTTP writes and
streaming chat responses block cleanup, and cleanup blocks new writes until it
finishes. Close other CLI processes sharing this data directory before cleanup.

Interaction/feedback events and durable job receipts are retained. Training and
knowledge use those events for provenance/freshness checks, and keeping completed
receipts prevents unchanged data from being regenerated solely by a restart.
New feedback, code changes, or a future extraction-policy update may generate
new artifacts. Repository source files, models, indexes, credentials, and
configuration are outside the cleanup categories.

When saved chats are removed, the current browser refreshes its sidebar and
disposes the corresponding cached conversations, starting a new chat if needed.

## HTTP API

| Method | Path | Response |
| --- | --- | --- |
| `GET` | `/api/learning/settings` | Current project learning choices |
| `PUT` | `/api/learning/settings` | Saved choices after a partial boolean patch |
| `GET` | `/api/settings/resources[?after=<timestamp>]` | Cached `current`, incremental `history`, retention/intervals, collector identity |
| `GET` | `/api/settings/cleanup?olderThanDays=30` | Category `count`/`bytes` preview |
| `POST` | `/api/settings/cleanup` | `deleted`, `failed`, `bytesFreed`, `categories`, `deletedChatIds` |

Learning PUT accepts a partial JSON object, including partial category/type maps:

```json
{ "knowledgeCapture": false, "knowledgeRefresh": false, "evals": false,
  "categories": { "debugging": false }, "kinds": { "preferences": false } }
```

Unknown keys and non-boolean values return 400. PUT requires `application/json`,
rejects a mismatched browser Origin, and serializes writes. Settings remain
accessible when the overall browser learning toggle is off. Disabled feedback or
review components reject new writes with 409 while historical records remain
readable. The launcher-level disable makes all learning routes unavailable.

Cleanup POST accepts JSON:

```json
{ "categories": ["chats", "training", "knowledge"], "olderThanDays": 30 }
```

`olderThanDays` must be an integer from 0 to 36500; **0 means all ages**. Category
selections must be nonempty, unique, and drawn from the three names above. Invalid
input returns 400, concurrent writes/learning return 409, and incorrect methods
return 405. POST requires `application/json` and rejects a mismatched browser
Origin. Per-file deletion failures are counted in `failed` and logged; successful
deletions still update the browser cache. Responses are not cached.

### Daemon transport

The loopback-only daemon endpoints are `GET /resources?after=<timestamp>`,
`POST /resources/clients` with `{ "pid": <web PID> }`, and
`POST /resources/refresh`. Registration and refresh only enqueue background work.
The agent relays JSON bytes without parsing/re-encoding the historical payload.

### Performance verification

A focused macOS harness used 20,001 files (80 directories of 250 one-byte files,
plus a probe file), concurrent HTTP file-read probes every 5 ms, a fixed two-second
measurement window, and three trials. Baseline: `b59493e`.

| Median measurement | Agent collector baseline | Daemon collector |
| --- | ---: | ---: |
| Agent CPU time in the two-second window | 1,120.7 ms | 316.9 ms |
| Disk sweep wall time | 1,106.7 ms | 597.0 ms |
| Cold metrics read | waited for the 1,106.7 ms sweep | 0.21 ms cached reply |

This is approximately **72% less agent CPU** in the harness. A cold cached reply
may initially be empty; collection continues independently and the UI briefly
polls for initial data. The harness's ordinary HTTP latency was already low, so
these numbers demonstrate removal of collection CPU and cold-read waiting rather
than a claim about LLM response speed.
