# Standalone Rust web runtime, idle reclamation, and rollback

Parent `6d438e8` (following Wave 1 merges at `609f83f`: `2c3ffcc` R3-2 schedules,
`d0b6414` R3-1/R3-3/R3-4 local views, `9e15be9` R2-3/R2-5m session store,
`e982c75` R4-3a/R4-3b/R4-4 execution worker and supervisor, `4ccdf70` R2-4/R2-5
active run manager; and Wave 2 merges: `760236d` docs/harness, `7322bd4` Go
launcher standalone mode, `b279e22` Rust `web/runtime/` integration).

Environment: `Linux 6.18.65 x86_64`, Node `v22.23.5`, Rust `1.100.0`
(`0ef1bc386`), Go `1.24.3 linux/amd64`. All checks use disposable homes and the
scripted demo provider. No live provider keys or real transcripts are used.

## Standalone 4-phase verification

```sh
python3 -m scripts.perf.runtime_standalone "$LAUNCHER" --root "$ROOT" \
  --json-out "$RESULTS"
```

Each storage backend (`json` and `sqlite`) runs four phases on a fresh home:

1. **Zero-Node local operations:** opens the UI, docs, canvas shell, projects,
   setup, models, commands, meta, citations, saved chat list/pages/search,
   extensions, usage, resources, saved Knowledge, Learning review queues,
   schedules, and code search with `0` Node processes running (`20` ops each).
2. **Cold and warm turns:** submits the first chat turn (spawns
   `agent/dist/execution.js` lazily over framed stdio), then submits a second
   turn verifying the warm worker PID is reused.
3. **Idle reclamation and post-idle turn:** waits for `CODEBERG_EXECUTION_IDLE_MS`
   to drain and stop the idle worker, then submits another turn verifying a new
   worker PID starts cleanly.
4. **Rollback to Node:** stops the standalone stack, sets
   `CODEBERG_WEB_RUNTIME=node`, restarts, and verifies saved chats, titles,
   transcripts, and `updatedAt` timestamps remain unchanged.

| Store | Phase 1 ops (zero Node) | Cold first event / token / total (ms) | Warm first event / token / total (ms) | Warm PID reused | Idle reclaim (ms) | Post-idle first event / token / total (ms) | Post-idle PID recycled | Rollback |
|---|---|---|---|---|---|---|---|---|
| `json` | 20 | 524.95 / 1283.03 / 2035.80 | 70.05 / 823.14 / 1573.00 | yes | 1548.05 | 547.08 / 1306.67 / 2064.94 | yes | ok |
| `sqlite` | 20 | 486.69 / 1244.30 / 1983.93 | 53.64 / 808.69 / 1537.41 | yes | 1556.33 | 547.80 / 1309.61 / 2073.01 | yes | ok |

Suite medians across both stores: cold first token `1263.66 ms`, warm first
token `815.91 ms`, post-idle first token `1308.14 ms`, idle reclaim
`1552.19 ms` (`all_zero_node_local: true`, `all_warm_reused: true`,
`all_idle_recycled: true`). Timings include the scripted demo provider delay.

## Fixes required during integration

- **Route inventory alignment:** renamed `backend/src/web/runtime/tests.rs` to
  `runtime_test.rs` and added `GET /api/learning/knowledge` and
  `GET/PUT /api/settings/themes` to `docs/daemon-runtime-inventory.md`.
- **SQLite rollback equality:** `readUIMessageStream` emits explicit
  `undefined` properties (`metadata: undefined`, `providerMetadata: undefined`)
  and key ordering can differ after JSON/SQLite round-trips. Because SQLite has
  no `.meta/<id>.json` sidecar, Node invokes `saveRunSession` on startup;
  `sameMessages` in `agent/src/web/runs/persistence.ts` now compares
  JSON-normalized values with `isDeepStrictEqual`, and
  `backend/src/session_store/reconstruct.rs` compares JSON `Value` objects
  without key-order sensitivity. A regression test in
  `agent/src/web/runs/persistence.test.ts` guards `updatedAt` preservation.

## Verification

- `make check`: Rust formatting, Clippy (`-D warnings`), `255` passed, `0`
  failed, `1` ignored (macOS CoreML test).
- `make launcher-check`: size-lint, vet, and tests passed across all `14` Go
  packages (cached after Wave 2 merge checks with `-race`).
- `agent`: lint, `test:lint` (`12` passed), typecheck, focused Vitest (`34`
  files, `148` passed, `1` skipped), and build passed.
- `agent/web-ui`: lint, typecheck, and build passed.
- `python3 -m unittest discover -s scripts/perf`: `25` passed (`0.233s`).
- Packaged regression replays (JSON and SQLite, Node and Rust listeners):
  - `python3 -m scripts.perf.runtime_admission_stop "$LAUNCHER" --root "$ROOT"` — `4/4` passed.
  - `python3 -m scripts.perf.runtime_admission_read "$LAUNCHER" --root "$ROOT"` — `4/4` passed.
  - `python3 -m scripts.perf.runtime_journal_recover "$LAUNCHER" --root "$ROOT"` — `4/4` passed.

## Scope and rollback

This gate verifies opt-in `CODEBERG_WEB_RUNTIME=standalone` on Linux. Live
macOS/Windows upgrade testing and multi-trial noise baselines against R0-2
remain outside this single Linux run. Stop Codeberg and set
`CODEBERG_WEB_RUNTIME=node` to roll back at any time; `rust` proxy mode also
remains available.

## Default switch (R5-2)

In the follow-up R5-2 change, `DefaultWebRuntime()` in
`launcher/internal/config/runtime.go` selects `standalone` when
`CODEBERG_WEB_RUNTIME` is unset on Unix and keeps `node` on Windows (matching
the `cfg!(unix)` guard on `web_standalone` in `backend/src/main.rs`). Explicit
`CODEBERG_WEB_RUNTIME=node` rollback and `rust` proxy mode remain supported.

Verification after rebuilding the launcher binary and `agent/web-ui/dist`:

- `make launcher-check`: size-lint, vet, and tests passed across all `14` Go
  packages.
- `go test -C launcher -count=1 -race ./...`: all `14` packages passed with `0`
  races.
- Docs Vitest checks (`src/web/docs-examples.test.ts`,
  `src/web/docs-reference.test.ts`, `web-ui/src/docs/`): `7` files, `35` passed.
- `agent/web-ui`: lint, typecheck, and build passed.
- `python3 -m unittest discover -s scripts/perf`: `25` passed (`0.205s`).
- `python3 -m scripts.perf.runtime_standalone "$LAUNCHER" --root "$ROOT"`:
  - `json`: `20` zero-Node ops, cold first token `1384.14 ms` (`first_event`
    `627.67 ms`, `total` `2132.15 ms`), warm `818.55 ms` (PID reused), idle
    reclaim `1484.66 ms`, post-idle `1314.98 ms` (PID recycled), rollback `ok`.
  - `sqlite`: `20` zero-Node ops, cold first token `1309.76 ms` (`first_event`
    `548.76 ms`, `total` `2059.11 ms`), warm `810.63 ms` (PID reused), idle
    reclaim `1555.67 ms`, post-idle `1278.73 ms` (PID recycled), rollback `ok`.
  - Medians: cold first token `1346.95 ms`, warm `814.59 ms`, post-idle
    `1296.86 ms`, idle reclaim `1520.16 ms`.
- Empty-config smoke launch (`CODEBERG_WEB_RUNTIME` unset, empty `config` file,
  demo agent): `codeberg-d` owned both daemon and web ports with `0` Node
  processes across `GET /`, `/api/projects`, `/api/sessions`, and `/api/setup`;
  the first `POST /api/chat` returned SSE `x-codeberg-status: running` through
  `finish` and spawned `1` `execution.js` child under `codeberg-d`; restarting
  with `CODEBERG_WEB_RUNTIME=node` moved the web port back to `node` with an
  identical saved session (`messages=2`, unchanged `updatedAt`).

Multi-trial R0-2 noise baselines, macOS/Windows upgrade matrices, and R5-3
(retiring legacy `node`/`rust` paths after a compatibility window) remain
outside this change.
