# Full Rust Migration & Documentation Cleanup Plan

**Objective:** Eliminate Node.js from Codeberg's runtime completely — on Linux, macOS, and Windows — by migrating the remaining TypeScript execution engine (`agent/src/`, ~44.5k lines) into clean, modular, trait-driven Rust inside `codeberg-d`, delegating provider protocols to OSS **`genai`** and MCP protocols to official OSS **`rmcp`**, retiring legacy Node/proxy/worker paths (`R5-3`), and removing ~240+ obsolete documentation and historical benchmark files.

**Integration branch:** `develop` (branched cleanly from `master` at `9f6e3890`). All phase PRs target `develop`; `develop` merges into `master` only after full end-to-end verification.

**Current status & next up:** **ALL milestones (`M0-a`–`M9`) plus two independent zero-context blind security & parity audits (Round 1 PRs `#296`–`#302`, Round 2 PRs `#303`–`#304`) are complete and merged into `develop`!** Zero Node.js runtime code, dependencies, or bundled binaries remain on Linux, macOS, or Windows. `make dist` is **118 MiB uncompressed** (0 `node` binaries, 0 `dist/libexec/agent`). **Next step:** user review & merge of `develop` → `master` when ready.

> [!NOTE]
> **Runtime Node vs. Build-Time Frontend:** The browser SPA (`web-ui/`, React/TSX) compiles to static HTML/JS/CSS (`web-ui/dist/`) served directly by `codeberg-d`. End users and release packages need **zero Node.js** at runtime. Only contributors and CI build the static SPA bundle.

---

## 0. Progress & Handoff Checklist

**Status key:** `[ ]` planned, `[~]` in progress, `[x]` verified & merged to `develop`, `[!]` blocked.
**Rule for every agent:** Before finishing a PR into `develop`, update the corresponding row(s) below with the PR number / commit SHA and verification result, and update the **Current status & next up** line above so the next agent can resume immediately.

| ID | Phase / Deliverable | Where | Verify with | Status |
|---|---|---|---|---|
| `M0-a` | Prune obsolete docs & 226 historical benchmarks; update broken links; commit migration plan | `docs/`, `scripts/perf/fixtures/` | `python3 -m unittest discover -s scripts/perf`, `make launcher-check`, docs Vitest | `[x]` Merged to `develop` (`024342a2`) |
| `M0-b` | Cargo workspace (`backend` + 4 crates), lock OSS `genai` & `rmcp`, capture golden UI stream v1 fixtures | `Cargo.toml`, `crates/*`, `crates/codeberg-agent/tests/fixtures/` | Workspace `fmt`, Clippy `-D warnings`, golden stream tests (3/3) | `[x]` Merged to `develop` (`93d045ef`) |
| `M1-a` | `codeberg-llm`: `LlmProvider` trait, `GenaiProvider` (`genai 0.7.7`), `models.yml` `ModelRegistry`, pricing, secret redactor | `crates/codeberg-llm/src/` | `cargo test -p codeberg-llm` (12/12 core + SSE mock tests) | `[x]` PR [#283](https://github.com/Midwayne/codeberg/pull/283) merged (`ac6280b0`) |
| `M1-b` | `codeberg-llm`: Deterministic `DemoProvider` matching `agent/src/providers/demo/` | `crates/codeberg-llm/src/demo*.rs` | `cargo test -p codeberg-llm --test demo_tests` (5/5) | `[x]` PR [#283](https://github.com/Midwayne/codeberg/pull/283) merged (`ac6280b0`) |
| `M2-a` | `codeberg-agent`: UI Message Stream v1 encoder (all 30 chunks), context store/spilling/paging/grep, request budgets, worklist (`add`/`read`/`retire`), hooks (`/enhance`, `/dumb`, `/solo`) | `crates/codeberg-agent/src/{stream_v1,context,budget,worklist,hooks}/` | `cargo test -p codeberg-agent` (21/21 integration tests + golden parity) | `[x]` PR [#281](https://github.com/Midwayne/codeberg/pull/281) merged (`5096addc`) |
| `M2-b` | `codeberg-agent`: Multi-step `AgentLoop`, parallel tool execution, liveness/stall timeouts, compaction, prompts/cache breakpoints, proactive helpers, aux tasks (`title`/`theme`/`generate`) | `crates/codeberg-agent/src/{agent,prompts,tasks,proactive}/` | `cargo test -p codeberg-agent --test agent_loop` (10/10) | `[x]` PR [#285](https://github.com/Midwayne/codeberg/pull/285) merged (`5036cad2`) |
| `M3-a` | In-process `CodeSearchBackend` trait & `codeberg-d` `InProcessBackend` impl (zero loopback HTTP; `search_code`, `search_bundle`, `batch_lookup`, `repo_map`, lexical fallback) | `crates/codeberg-agent/src/tools/codebase/`, `backend/src/{api,projects}/in_process.rs` | `codebase_tools` (9/9) + `in_process_codebase_tools` (1/1) | `[x]` PR [#288](https://github.com/Midwayne/codeberg/pull/288) merged (`f8f3814d`) |
| `M3-b` | Native Rust Web (`fetch_url` SSRF guard + HTML→MD, `web_search` SearXNG) & Canvas tools (note: gate `rustix` under `cfg(unix)` in M8) | `crates/codeberg-agent/src/tools/{web,canvas}/` | `cargo test -p codeberg-agent --lib` (22/22 SSRF/HTML/HTTP/Canvas tests) | `[x]` PR [#282](https://github.com/Midwayne/codeberg/pull/282) merged (`1e705669`) |
| `M4-a` | `codeberg-mcp`: Official OSS `rmcp 3.17.1` client (stdio, Streamable HTTP; legacy SSE returns `unsupported_mcp_transport`), `dbmcp`, `mcp.json` hot-reload, server pool | `crates/codeberg-mcp/src/` | `cargo test -p codeberg-mcp` (14/14 config, names, HTTP & stdio tests) | `[x]` PR [#284](https://github.com/Midwayne/codeberg/pull/284) merged (`2d8308e3`) |
| `M4-b` | `McpBridge` (`load_mcp_tools`, `read_only_hint` on `McpToolDescriptor`), Python `run_script` stdio JSON-RPC bridge, Python Browser Use supervisor | `crates/codeberg-agent/src/tools/{mcp_bridge,script,browser}/`, `crates/codeberg-mcp/` | `mcp_bridge` (2/2), `script_tool` (3/3), `browser_tool` (3/3) | `[x]` PR [#286](https://github.com/Midwayne/codeberg/pull/286) merged (`34c81222`) |
| `M5-a` | Scoped subagent execution (`explorer`/`worker`/custom roles), parallel fan-out, live `data-subagent-progress` streaming, transcripts & recovery | `crates/codeberg-agent/src/subagents/` | `cargo test -p codeberg-agent --test subagents` (5/5) | `[x]` PR [#287](https://github.com/Midwayne/codeberg/pull/287) merged (`f803fbd3`) |
| `M5-b` | Multi-model Decision Router, catalog, JSON-schema validation, file attachments, response cache, distribution & usage attribution | `crates/codeberg-agent/src/decisions/` | `cargo test -p codeberg-agent --test decisions` (5/5) | `[x]` PR [#287](https://github.com/Midwayne/codeberg/pull/287) merged (`f803fbd3`) |
| `M6-a` | `codeberg-learning`: Knowledge subsystem (canonical `.md` frontmatter store, extraction, study, commit-only freshness, BM25 retrieval, dreaming, portable packs, `KnowledgeEngine`) | `crates/codeberg-learning/src/knowledge/`, `backend/src/local_views/learning/knowledge.rs` | `knowledge` (6/6) + `local_views` (8/8) | `[x]` PR [#289](https://github.com/Midwayne/codeberg/pull/289) merged (`832da47f`) + wired |
| `M6-b` | `codeberg-learning`: Learning subsystem (feedback, durable queue, extraction, review datasets, evals & judge) & full `GET/POST/PUT/PATCH` HTTP routes | `crates/codeberg-learning/src/learning/`, `backend/src/web/runtime/learning*.rs` | `learning` (5/5) + `learning_routes` (2/2) + `runtime_test` | `[x]` PR [#290](https://github.com/Midwayne/codeberg/pull/290) merged (`81750266`) + wired |
| `M7` | Native cutover (`NativeRunExecutor` default, `CODEBERG_EXECUTION_ENGINE=node` rollback) & zero-Node lifecycle + latency/RSS benchmarks | `backend/src/web/runtime/native_exec/`, `backend/tests/native_runtime.rs`, `scripts/perf/bench_native_vs_node.py` | `native_runtime` (5/5), 5-trial release benchmark (cold 127.61 ms vs 704.17 ms, warm 117.52 ms vs 153.18 ms, grep 102.82 ms vs 162.00 ms, RSS 26.36 MiB vs 109.62 MiB, 0 vs 1 Node) | `[x]` PR [#292](https://github.com/Midwayne/codeberg/pull/292) merged (`b4225bf4`) + CI fixes |
| `M8` | Cross-platform Windows native parity (`platform/{unix,non_unix}.rs`, remove `cfg!(unix)` barriers, gate `rustix` in `codeberg-agent`, Windows CI) | `backend/src/platform/`, `.github/workflows/ci.yml`, `crates/codeberg-agent/Cargo.toml` | Linux, macOS & Windows CI green | `[x]` PR [#291](https://github.com/Midwayne/codeberg/pull/291) merged (`51d747e7`) + CI fixes |
| `M9` | Retire Node runtime (`agent/src/`, `--agent-worker`, `backend/src/execution/`, Node bundling in dist & launcher), move `agent/web-ui` → `web-ui`, Windows Go parity, update `mcps.md` SSE note, final docs & changelog | Repo-wide | `make check`, `make launcher-check`, `make web-ui-check`, `scripts`, `make dist` (0 Node) | `[x]` PRs [#295](https://github.com/Midwayne/codeberg/pull/295) (`5b2313ad`), [#294](https://github.com/Midwayne/codeberg/pull/294) (`b7849887`), [#293](https://github.com/Midwayne/codeberg/pull/293) (`f2652933`) + seam fixes |
| `Audit-R1` | Round-1 zero-context blind audit across all 6 domains vs `origin/master` (`agent/src/**`): LLM/MCP, agent loop/context, tools/subagents/decisions, knowledge/learning, runtime wiring, platform/routes/launcher/docs | Repo-wide | Workspace `fmt`, Clippy `-D warnings`, 437 Rust tests, Go launcher, web-ui, scripts | `[x]` PRs [#296](https://github.com/Midwayne/codeberg/pull/296)–[#302](https://github.com/Midwayne/codeberg/pull/302) merged (`a0a46134`–`f52178e4`) |
| `Audit-R2` | Round-2 independent zero-context verification audit across all domains + final polish fixes (Anthropic Opus 4.7 thinking replay & interleaved order, `evaluation-*` batch runner, `BrowserHub` multi-project/chat scoping, SVG/JSON-schema/symlink hardening, learning runtime edges) | `crates/**`, `backend/**`, `web-ui/src/docs/` | `cargo fmt` + `clippy -D warnings` + **466/466** Rust tests, `make launcher-check` (14/14 + Windows cross-build), `make web-ui-check` (165/165 files, 784/784 tests), `scripts` (20/20), `make dist` (118 MiB, 0 Node) | `[x]` PRs [#303](https://github.com/Midwayne/codeberg/pull/303) (`af1d1b8f`), [#304](https://github.com/Midwayne/codeberg/pull/304) (`3aec76cb`) merged |

---

## 1. Current State & Exact Footprint Audit

The daemon runtime migration (`R0`–`R5-2`) is now merged into `master` (`3cf99e1e`). On Unix, `codeberg-d` already owns the browser HTTP/SSE listener, UI/docs/canvas assets, project registry, setup/model catalog reads & writes, JSON/SQLite session store, chat search, active run manager & journal recovery, durable schedules, local views, paired launcher controls, and usage/resource monitoring.

What still requires Node (`agent/dist/execution.js`) at runtime:

| Subsystem | Current TS Path | Prod Files | Prod Lines | Complexity / Risk |
|---|---|---:|---:|---|
| Knowledge & Continuous Learning | `agent/src/core/learning/` | 147 | 11,811 | High (largest module; keep Knowledge vs. Learning strictly separate) |
| Canvas agent tools | `agent/src/core/canvas/` | 27 | 1,857 | Low (scene storage/HTTP already in Rust `local_views::canvas`) |
| Request budgeting & accounting | `agent/src/core/request-budget/` | 18 | 1,655 | Medium |
| Context files, spill & paging | `agent/src/core/context/` | 17 | 1,589 | Low (native grep/spill logic already in Rust) |
| MCP client & server pooling | `agent/src/core/mcp/` | 18 | 1,515 | High (stdio, Streamable HTTP, SSE JSON-RPC 2.0) |
| Core agent loop & timeouts | `agent/src/core/agent/` | 16 | 1,108 | High (multi-step loop, parallel tools, cancellation, liveness) |
| Subagents (`explorer`, roles) | `agent/src/core/subagents/` | 14 | 952 | Medium (reuses core agent loop) |
| Code & daemon tools | `agent/src/core/tools/` | 16 | 847 | Low (becomes **in-process** Rust calls — eliminates loopback HTTP!) |
| Python `run_script` bridge | `agent/src/core/script/` | 9 | 810 | Medium (bidirectional JSON-RPC over Python stdio) |
| Browser Use bridge | `agent/src/core/browser/` | 11 | 704 | Low–Medium (spawns existing Python worker; no Node required) |
| Decision router & cache | `agent/src/core/decisions/` | 10 | 690 | Low–Medium |
| Web tools (`fetch_url`, SearXNG) | `agent/src/core/web/` | 11 | 674 | Low (SSRF checks, bounded HTML→Markdown, SearXNG client) |
| System & task prompts | `agent/src/core/prompts/` | 12 | 558 | Low |
| Worklist, background, hooks, proactive | `agent/src/core/{worklist,background,hooks,proactive}/` | 24 | 1,255 | Low |
| Core utilities (compaction, history, cache, evidence, branch) | `agent/src/core/*.ts` | 55 | ~5,500 | Medium |
| LLM providers (Anthropic, OpenAI, Google, OpenAI-compat, Demo) | `agent/src/providers/` | 12 | ~900 | High (wire-exact SSE streaming, thinking/reasoning, caching, tools) |
| Execution stdio shim + legacy `web/` | `agent/src/execution/`, `agent/src/web/` | 178 | ~12,500 | **Retired directly** (most of `web/` is already ported to Rust!) |
| **Total TypeScript Runtime** | `agent/src/` | **475** | **44,516** | ~30% (`agent/src/web/` + `execution/`) is deleted outright, not ported |

**Documentation & benchmark bloat found:**
- `docs/benchmarks/`: **226 files (~3.8 MB)** of historical/completed experiment logs (`daemon-runtime/R0-1..R4-3/`, `perf-plan/`, `agent-rewrite/`, `graph-quality/`, `search-bundle/`, dated 2026 snapshots).
- `docs/*.md`: **21 files (5,471 lines)** — many are completed migration plans, C-indexer articles, or duplicates of the canonical in-app docs (`agent/web-ui/src/docs/content/*.md`).
- `scripts/perf/`: **171 files** — mostly one-off Node↔Rust proxy migration replays.

---

## 2. Target Architecture

```mermaid
flowchart LR
    User["Browser SPA (web-ui/dist)"] -->|"HTTP + SSE UI Message Stream v1"| Daemon
    CLI["Go Launcher (codeberg CLI)\nInstall, config, upgrades, controls"] -->|"Starts & supervises\n(Zero Node check)"| Daemon

    subgraph Daemon["Single Rust Binary (codeberg-d)"]
        direction TB
        Web["HTTP/SSE Web Runtime\n(Projects, Sessions, Runs, Schedules, Views)"]
        Agent["codeberg-agent\n(Loop, Context, Budgets, Hooks, Subagents)"]
        LLM["codeberg-llm\n(Anthropic, OpenAI, Google, Compat, Demo)"]
        Tools["In-Process Tool Registry\n(Search, Graph, Web, Canvas, MCP, Decisions)"]
        Learn["codeberg-learning\n(Knowledge Findings vs. Learning Datasets/Evals)"]
        Index["Indexer, Watcher & Vector Store\n(Tree-sitter, ONNX, usearch/Qdrant/pgvector)"]

        Web --> Agent
        Web --> Learn
        Agent --> LLM
        Agent --> Tools
        Agent --> Learn
        Tools -->|"Direct in-process calls\n(Zero loopback HTTP)"| Index
    end

    Tools -->|"Optional stdio/HTTP"| MCP["External MCP Servers & built-in dbmcp"]
    Tools -->|"Optional stdio"| Py["Python Sidecars\n(run_script / Browser Use)"]
    Tools -->|"Optional HTTP"| Searx["Managed SearXNG"]
```

### Cargo Workspace Decomposition (Clean Boundaries & Fast Rebuilds)

Instead of piling 30k+ lines of agent code into one monolithic `backend/` crate, organize the repository as a **Cargo workspace** producing the single `codeberg-d` binary (keeping `make build` and `make check` unchanged):

| Crate | Single Responsibility | Dependency Rule |
|---|---|---|
| `crates/codeberg-llm` | Thin `LlmProvider` trait over OSS **`genai`** (Anthropic, OpenAI Chat/Responses, Google Gemini, OpenAI-compatible endpoints) + offline `DemoProvider`, `models.yml` `ModelRegistry`, pricing/usage, retry & cancellation | Zero dependency on `codeberg-d` |
| `crates/codeberg-mcp` | MCP client built on official OSS **`rmcp`** SDK (`stdio`, Streamable HTTP, SSE), built-in `dbmcp`, `mcp.json` loader, server pool | Zero dependency on `codeberg-llm` or `codeberg-d` |
| `crates/codeberg-agent` | Core agent loop, UI Message Stream v1 encoder, context/spill/compaction, request budgets, prompts, hooks, worklist, subagents, decisions, web/canvas/script/browser tools | Depends on `codeberg-llm`, `codeberg-mcp`, and a narrow `CodeSearchService` trait |
| `crates/codeberg-learning` | Strictly separated **Knowledge** (study, findings, watches, retrieval) and **Learning** (feedback, durable queue, extraction, dreaming, evaluation, JSONL export) | Depends on `codeberg-llm` + `codeberg-agent` traits |
| `backend/` (`codeberg-d`) | Binary entrypoint, indexer/watcher/vectors, HTTP/SSE web server, SQLite/JSON sessions, schedules, `CodeSearchService` impl, platform FS/process | Wires all crates together |

---

## 3. Coding Standards & Engineering Guardrails

Every phase strictly obeys `AGENTS.md`:

- **SOLID & Extensible Design:**
  - **Single Responsibility:** Every Rust module has one clear purpose and stays **≤ ~200 lines** (split by responsibility rather than packing logic).
  - **Open/Closed & Dependency Inversion:** Define focused traits (`LlmProvider`, `ToolExecutor`, `ToolSource`, `McpConnection`, `PromptHook`, `CodeSearchBackend`, `ExecutionBackend`, `PlatformFs`) so new providers, tools, or transports plug in without modifying the core loop — while delegating provider wire protocols to OSS **`genai`** and MCP wire protocols to OSS **`rmcp`** rather than hand-rolling HTTP/SSE/JSON-RPC adapters.
  - **DRY:** Share one JSON schema validator, one secret redactor, and one atomic `O_NOFOLLOW` / reparse-point file helper across all crates, and rely on maintained OSS crates (`genai`, `rmcp`) for upstream protocol evolution.
  - **Exhaustive `match`:** Use strongly typed enums for provider events, UI Message Stream v1 chunks, tool outcomes, and error codes (stable `code` + actionable `message`).
- **Readability & Whitespace:**
  - Blank lines between logical steps, declarations, validation, setup, processing, and cleanup in both production code and tests.
  - Imports (`use`) strictly at the top of every Rust module; `cargo fmt --all --check` and `cargo clippy --locked --release --all-targets --all-features -- -D warnings` on every commit.
- **TDD & High-Value Tests:**
  - Write a failing parity/regression test before implementing each behavior.
  - Golden wire fixtures captured from the real TypeScript agent guarantee exact **AI SDK UI Message Stream v1** compatibility with `@ai-sdk/react` and identical on-disk JSON/SQLite/JSONL schemas.
  - Never replay identical behaviors across providers when one parameterized contract test suffices; never assert fixed prose strings when testing prompt assembly.
- **Evidence-Based Performance:**
  - Capture a baseline before cutover (cold first token, warm follow-up, RSS, tool-loop latency) and verify median improvements across ≥5 trials before claiming wins.
- **User-Facing Docs & Changelog:**
  - Keep `web-ui/src/docs/content/*.md` updated in the same commit whenever configuration, models, tools, MCPs, Knowledge, Learning, or troubleshooting changes.
  - Keep **Knowledge** (accumulating codebase findings) and **Learning** (reviewed datasets/evals/RL) strictly distinct.
  - Keep `CHANGELOG.md` simple, user-facing, and free of internal paths/endpoints.

---

## 4. Documentation & Historical Artifact Cleanup Audit (Phase M0)

> [!IMPORTANT]
> Before writing new Rust crates, clean the repository signal-to-noise ratio in two surgical passes: **M0** removes dead/duplicate docs immediately (preserving anything still tested by CI), and **M9** removes the remaining Node-runtime docs (`backend/docs/agent-worker.md`, `agent/README.md`, `docs/daemon-runtime-inventory.md`, `docs/daemon-runtime-plan.md`, and obsolete `scripts/perf/` replays) once Node is gone.

### Remove Immediately in M0

| Path | Size / Count | Why Unnecessary |
|---|---:|---|
| `docs/benchmarks/` | 226 files (~3.8 MB) | Completed historical benchmark dumps (git history preserves all of them) |
| `docs/indexer-explained.md` | 876 lines | Explicitly describes the retired C indexer (`cberg-index`) |
| `docs/search-math.md` | 431 lines | Explicitly describes the retired C indexer math |
| `docs/agent-rewrite-plan.md` | 394 lines | Completed historical plan |
| `docs/web-performance.md` | 340 lines | Completed historical investigation |
| `docs/performance-plan.md` | 249 lines | Completed historical plan |
| `docs/agent-accuracy.md` | 210 lines | Outdated roadmap superseded by in-app evaluations guide |
| `docs/token-efficiency.md` | 167 lines | Historical experiment notes |
| `docs/performance-handoff.md` | 142 lines | Completed handoff notes |
| `docs/canvas.md`, `docs/continuous-learning.md`, `docs/mcp.md`, `docs/models.md`, `docs/multi-repo.md`, `docs/projects.md`, `docs/releases.md`, `docs/settings.md` | 8 files (1,415 lines) | Duplicate user guides whose canonical, tested source lives in `agent/web-ui/src/docs/content/*.md` (fix the one comment in `launcher/internal/config/config.init.example` referencing `docs/mcp.md` → in-app **Docs → MCP servers**) |

### Keep & Maintain (Lean Canonical Doc Set)

| Path | Role |
|---|---|
| `README.md`, `DESIGN.md`, `AGENTS.md`, `CHANGELOG.md`, `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, `THIRD_PARTY.md` | Root governance, overview, architecture |
| `docs/README.md` | Slimmed index pointing to canonical in-app docs and developer docs |
| `docs/development.md`, `docs/RELEASING.md`, `docs/assets/` | Contributor setup, release checklist, README demo media |
| `docs/rust-migration-plan.md` | Single active migration tracker (this plan, deleted or condensed at M9) |
| `backend/docs/http.md`, `backend/docs/test-coverage.md` | Authoritative HTTP/SSE API contract & test map |
| `backend/README.md`, `launcher/README.md`, `agent/web-ui/README.md` (→ `web-ui/README.md`), `training/README.md` | Per-component developer READMEs |
| `agent/web-ui/src/docs/content/*.md` (→ `web-ui/src/docs/content/*.md`) | Canonical end-user guide served at `/docs` |

### Defer Removal Until M9 (Still Active While Node Rollback Exists)
- `docs/daemon-runtime-inventory.md` (asserted by `scripts/perf/test_runtime_inventory.py` until Node proxy/rollback is retired)
- `docs/daemon-runtime-plan.md` (referenced until R5-3 closes)
- `backend/docs/agent-worker.md` & `agent/README.md`
- Obsolete Node↔Rust migration replay scripts in `scripts/perf/` (keep a lean `scripts/perf/` benchmark harness for pure-Rust latency/memory verification).

---

## 5. Phased Execution Roadmap (M0 – M9)

Each phase ships as an independently verifiable PR on `develop` (or parallel worktree tracks merged cleanly, just like Wave 1 & Wave 2 of the daemon migration).

### Phase M0 — Doc Cleanup, Workspace Setup & Wire Contract Freeze
- **Docs cleanup:** Execute the M0 removal table above, update `docs/README.md` and `launcher/internal/config/config.init.example`, commit `docs/rust-migration-plan.md`, and verify all docs Vitest checks (`docs-examples.test.ts`, `docs-reference.test.ts`, `web-ui/src/docs/`) and `scripts/perf` unit tests pass.
- **Cargo workspace scaffolding:** Convert root `Cargo.toml` to a workspace with `backend/`, `crates/codeberg-llm`, `crates/codeberg-mcp`, `crates/codeberg-agent`, and `crates/codeberg-learning`.
- **Golden wire fixtures:** Capture canonical AI SDK UI Message Stream v1 SSE recordings (text, reasoning, parallel tool calls, tool errors, citations/sources, interactive UI `json-render`, subagent progress, stop/abort, title/theme tasks) from the live TS agent as offline parity fixtures for M1–M6.
- **Exit gate:** `make check`, `make launcher-check`, `make agent-check`, and `python3 -m unittest discover -s scripts/perf` all green.

---

### Phase M1 — Native Rust LLM Provider Layer (`crates/codeberg-llm`)
- **OSS-first provider architecture (`genai`):**
  - Delegate all upstream provider wire protocols (HTTP, SSE framing, retries, auth headers, prompt caching, reasoning/thought-signature preservation across tool turns, tool calling, vision) to the maintained Rust OSS crate **`genai`** rather than hand-rolling Anthropic/OpenAI/Gemini adapters.
  - Wrap `genai::Client` behind a thin, SOLID, extensible `LlmProvider` trait (`stream(&self, req: ModelRequest, cancel: CancellationToken) -> Result<ModelEventStream, LlmError>` and `generate(...)`) so Codeberg's agent loop stays decoupled from upstream crate changes and can plug in offline/mock providers cleanly.
- **Core abstractions:**
  - Strongly typed `ModelRequest` (system prompt + cache breakpoints, messages with multimodal text/image/file parts, tool definitions with JSON schemas, reasoning effort, max output tokens, structured output schema).
  - Normalized `ModelEvent` enum (`ReasoningStart/Delta/End`, `TextStart/Delta/End`, `ToolCallStart/Delta/End`, `Source`, `Usage`, `Finish { reason }`, `Error`).
  - Secret-safe error sanitizer, bounded backoff retry on 429/5xx where appropriate, and pricing/cost calculator matching `agent/src/web/usage/pricing.ts`.
- **Provider adapters:**
  1. **`GenaiProvider` (`genai_provider.rs` + `target_resolver.rs`):** Configures `genai::Client` via `ServiceTargetResolver` / `ClientBuilder::append_provider_config` to route **Anthropic**, **OpenAI** (Chat & Responses), **Google Gemini**, and all `models.yml` **OpenAI-compatible** providers (`OpenRouter`, `Cloudflare`, `Typesafe`, Ollama, vLLM, custom `baseURL`/headers/env keys) through `genai`. Preserves Anthropic tool/prompt cache control and signed thinking blocks / thought signatures across tool turns.
  2. **`DemoProvider` (`demo.rs`):** Deterministic offline scripted provider matching `agent/src/providers/demo/` (plain, chunk/tool call, think/slow stream, title, theme) so `make demo` and all E2E tests work offline without API keys.
- **Model catalog unification:** Promote `backend/src/web/runtime/models_yaml.rs` + `backend/src/model_catalog.rs` + `serde-saphyr` (currently in `[dev-dependencies]`) into a shared production `ModelRegistry` with full provider resolution, overrides, and capability flags (`vision`, context window, effort levels, pricing).
- **Exit gate:** Offline integration tests exercising `GenaiProvider` against local mock HTTP SSE endpoints (OpenAI, Anthropic, Gemini, custom OpenAI-compatible) plus `DemoProvider` covering text, reasoning, tool calls, images, rate limits, mid-stream abort, and secret redaction; `cargo test -p codeberg-llm` + Clippy clean.

---

### Phase M2 — Core Agent Loop, UI Message Stream v1 & Context Engine (`crates/codeberg-agent`)
- **UI Message Stream v1 encoder (`stream_v1.rs`):**
  - Maps `AgentEvent` directly to exact JSON chunks consumed by `@ai-sdk/react` and `backend/src/session_store/reconstruct.rs` (`start`, `start-step`, `reasoning-*`, `text-*`, `tool-input-start/delta/available`, `tool-output-available/error`, `source-url`, `source-document`, `data-*`, `finish-step`, `finish`, `error`).
  - Verified against M0 golden wire fixtures and round-tripped through `session_store::reconstruct_assistant_message`.
- **Multi-step Agent Loop (`loop.rs`, `turns.rs`, `liveness.rs`, `model_deadline.rs`):**
  - Streaming step loop with parallel tool execution, per-tool & per-step timeouts, model liveness/stall detection, clean `CancellationToken` abort preserving partial output, and tool observation emission for run journals.
- **Request Budgeting & History Compaction (`budget/`, `context/`, `history.rs`, `compaction.rs`):**
  - Context window budgeting, large tool output spilling to scoped `.context/` files with paging/grep tools, history fitting, summarization compaction, evidence ledger, and worklist (`worklist/`).
- **Prompts, Hooks & Interactive UI (`prompts/`, `hooks/`, `proactive/`):**
  - System prompt assembly with deterministic tool ordering & cache breakpoints (`cache.rs`).
  - Built-in prompt hooks & slash commands (`/compact`, `/study`, etc.) plus dynamic command catalog (replacing the static generated manifest from `R3-5c1`).
  - Interactive UI (`json-render` catalog instructions & spec streaming) so charts, tables, forms, and code search cards render identically in the browser.
  - Auxiliary tasks (`tasks.rs`): chat title generation, custom theme generation, and generic `generate` helper.
- **Exit gate:** Deterministic replay tests with Demo & mock providers covering multi-step tool loops, parallel tools, context spilling, compaction, mid-step stop/cancel, liveness timeout, prompt hooks, and golden UI Message Stream v1 parity.

---

### Phase M3 — In-Process Tool Ecosystem (Daemon Search, Web, Canvas)
- **In-Process Codebase Tools (`tools/codebase.rs`):**
  - Define `CodeSearchBackend` trait implemented directly by `codeberg-d`'s `ProjectRegistry` / `Workspace` (`search_code`, `grep`, `read_file`, `find_symbol`, `references`, `trace_path`, `list_dir`, `outline`, `repo_map`, `search_bundle`, batched tool calls).
  - Eliminates HTTP loopback serialization, socket overhead, and duplicate timeouts during every tool call.
- **Native Web Tools (`tools/web/`):**
  - `fetch_url`: DNS-resolved SSRF guard (blocks loopback, private RFC1918/ULA, link-local, metadata IPs before connecting and on every redirect hop), size/time bounds, HTML-to-Markdown/text extraction, cancellation.
  - `web_search`: SearXNG JSON client integrated with `ToolSettingsOwner` (respecting `CODEBERG_WEB_USE`, managed/external SearXNG URL, and settings serialization).
- **Native Canvas Tools (`tools/canvas/`):**
  - Excalidraw scene read, create, update, element layout/sizing, style presets, schema validation, and lock-safe writes directly sharing `local_views::canvas`.
- **Exit gate:** Unit + integration parity tests for SSRF rejection (IPv4/IPv6/redirect), HTML extraction, SearXNG client, in-process `search_bundle` & codebase tools, and Canvas CRUD/lock concurrency.

---

### Phase M4 — Native MCP Client (`crates/codeberg-mcp`), Python `run_script` & Browser Use
Can run in parallel with M3 once M2's `ToolSource` / `ToolExecutor` traits land:
- **Native MCP Client (`crates/codeberg-mcp`) powered by OSS `rmcp`:**
  - Use the official Rust Model Context Protocol SDK (**`rmcp`**) behind a narrow `McpConnection` trait rather than hand-rolling JSON-RPC 2.0 / SSE MCP framing:
    - **Stdio transport (`rmcp::transport::TokioChildProcess`):** spawns local MCP servers with isolated env, 15s initialize timeout (without racy discovery retries), graceful shutdown + `kill_on_drop`.
    - **Streamable HTTP & SSE transports (`rmcp` HTTP/SSE client transports):** custom headers, `Mcp-Session-Id` tracking, and cancellation.
  - Tool discovery (`tools/list`), namespacing, `tools/call` with cancellation, active server pooling per project/config hash, `mcp.json` hot-reload, and built-in `dbmcp` integration.
- **Python `run_script` Tool (`tools/script/`):**
  - Spawns configured Python interpreter with the existing prelude and bidirectional JSON-RPC bridge so Python scripts invoke Codeberg's in-process Rust tools and allowed read-only MCP tools, with bounded stdout/stderr spilling to context files and cancellation.
- **Browser Use Tool (`tools/browser/`):**
  - Supervises the existing Python browser-use worker over stdio JSON-RPC (already Python, not Node), maintaining retained browser sessions per chat/project scope, vision model gating, and immediate cleanup when **Settings → Tools** disables web access or a chat/project is deleted.
- **Exit gate:** Real integration tests against a mock stdio MCP server, mock HTTP/SSE MCP server, built-in `dbmcp` (when built), real Python `run_script` tool calls & timeout/spill checks, and mock Python browser-use worker lifecycle & cancellation tests.

---

### Phase M5 — Subagents & Multi-Model Decision Router
- **Subagents (`agent/subagents/`):**
  - Reuses M2's core `AgentLoop` with scoped read-only tool subsets (`explorer` and specialized roles), parallel fan-out, live progress events emitted onto the parent UI Message Stream, bounded depth/turns, transcript persistence, and parent cancellation propagation.
- **Decision Router (`agent/decisions/`):**
  - Decision model catalog from `models.yml`, prompt/schema validation, file attachment handling, response caching, distribution/efficiency accounting, and usage attribution.
- **Exit gate:** Parallel subagent cancellation, progress streaming, transcript recovery, and decision cache/routing tests.

---

### Phase M6 — Knowledge & Continuous Learning Engine (`crates/codeberg-learning`)
Strictly maintains the architectural boundary between **Knowledge** and **Learning**:
- **Knowledge (`knowledge/`):**
  - Codebase study orchestrator (using M2/M5 agent loops with `CODEBERG_CODEBASE_STUDY_TOKENS`), finding extraction & deduplication, project-root source watches & commit-only freshness checks, and prompt retrieval injection so answers improve over time.
- **Learning (`learning/`):**
  - Feedback persistence (`POST /api/learning/feedback`), durable background job queue (`DurableJobQueue`), trajectory & dataset extraction (`DatasetStore`, matching `EXTRACTION_VERSION`), review candidate approve/reject/edit endpoints, dreaming pipeline, evaluation runner (`evaluateOutputs`, deterministic scorers + LLM judge), retrieval metrics, and JSONL dataset export.
- **Full HTTP wiring:** Replace the read-only `GET`-only guard in `backend/src/web/runtime/learning.rs` with full `GET/POST/PUT/DELETE` handlers backed by `codeberg-learning` (preserving origin checks, project isolation, `CODEBERG_LEARNING_USE=false` pause behavior, and existing on-disk JSON/JSONL formats).
- **Exit gate:** On-disk format compatibility tests reading/writing stores created by the TypeScript `LearningService`, full Knowledge study & freshness tests, Learning review/eval/export round-trips, and zero regressions on existing `local_views::learning` read tests.

---

### Phase M7 — Native Cutover, Dual-Engine Rollback & Benchmarks
- **Execution backend abstraction (`backend/src/web/runtime/execution_bridge.rs`):**
  - Introduce `ExecutionBackend` trait with:
    - `NativeRustBackend` (in-process `codeberg-agent` + `codeberg-learning`, **default**)
    - `NodeSubprocessBackend` (existing `ExecutionSupervisor`, temporary rollback via `CODEBERG_EXECUTION_ENGINE=node` during verification)
  - Wire `POST /api/chat`, due schedules (`schedule_bridge.rs`), chat titles, `POST /api/themes/generate`, and Knowledge/Learning triggers directly to `NativeRustBackend`.
- **Parity & performance verification:**
  - Verify **0 Node processes** across the ENTIRE application lifecycle: startup, browsing, settings, search, chat turns (cold & warm), tool loops, subagents, MCP, canvas, schedules, theme generation, and Knowledge/Learning!
  - Benchmark cold first token, warm follow-up, tool-call round-trip latency, and peak/idle RSS against the `R5-2` Node-on-demand baseline (≥5 alternating pairs, reporting medians & spread).
  - Verify JSON and SQLite session stores and run journals stay 100% compatible.
- **Exit gate:** Full Rust (`make check`), Go (`make launcher-check` + `-race`), web-ui (`lint`, `typecheck`, `build`), and E2E demo + live-mocked provider tests green with zero Node processes spawned at any point.

---

### Phase M8 — Cross-Platform Parity (Windows Native Support)
Currently `backend/src/main.rs` gates `web_standalone` behind `cfg!(unix)` because of `rustix::fs::OFlags::NOFOLLOW` and Unix signal/PID helpers. Removing Node everywhere requires Windows to run the exact same standalone Rust runtime:
- Add `backend/src/platform/` (`unix.rs`, `windows.rs`):
  - **Safe FS primitives:** Unix keeps `rustix` `openat` + `O_NOFOLLOW`; Windows uses `symlink_metadata` + `FILE_FLAG_OPEN_REPARSE_POINT` / canonical path containment checks and atomic replace (`MoveFileExW` / `tempfile::NamedTempFile::persist`).
  - **File locks:** Advisory locking via `flock` on Unix / `LockFileEx` on Windows (or Rust std `File::try_lock()` stabilized in Rust 1.89+ — we are on Rust 1.100.0!).
  - **Signals & process liveness:** `tokio::signal::ctrl_c()` cross-platform + `SIGTERM` on Unix; `sysinfo` / `OpenProcess` for PID lock liveness on Windows.
- Remove `cfg!(unix)` gates on `web_standalone`, `session_store`, `run_manager`, `schedules`, `local_views`, and `web/runtime`, and add a Windows GitHub Actions CI job (`windows-latest`) running `cargo check` / `cargo test` and `go test`.
- **Exit gate:** Linux, macOS, and Windows all default to the native Rust runtime with zero Node.

---

### Phase M9 — Complete Node Runtime Retirement (`R5-3`) & Packaging Diet
Once M7 & M8 are proven green across Linux, macOS, and Windows:
1. **Delete Node runtime & bridges:**
   - Remove `agent/src/`, `agent/package.json`, `agent/package-lock.json`, `agent/tsup.config.ts`, `agent/eslint.config.*`, `agent/tsconfig.json`, `agent/scripts/`, `agent/README.md`.
   - Move `agent/web-ui/` → `web-ui/` (standalone static SPA workspace; update `Makefile`, `launcher/` static asset paths, and CI).
   - Remove `backend/src/agent/` (`--agent-worker`), `backend/src/execution/` (Node stdio supervisor), `backend/src/web/` legacy `--web-socket-v1` proxy & private socket routes, and `CODEBERG_WEB_RUNTIME` / `CODEBERG_EXECUTION_IDLE_MS` / `CODEBERG_AGENT_WORKER` switches.
2. **Slim down launcher & release packages:**
   - Remove `NodeBinary()`, `deps.CheckNode()`, and `node` prerequisites from `launcher/internal/deps/`, `launcher/internal/config/`, `launcher/internal/run/`, and `codeberg doctor`.
   - Remove Node v26 download & bundling from `scripts/package-release.sh` (cutting ~80–100 MB per release tarball and eliminating Node CVEs from shipped releases).
   - Add native `codeberg ask` one-shot CLI support (optional, via `codeberg-d` / launcher) if CLI invocation is needed.
3. **Final doc & CI cleanup:**
   - Remove `docs/daemon-runtime-plan.md`, `docs/daemon-runtime-inventory.md`, `backend/docs/agent-worker.md`, and obsolete Node-migration replays in `scripts/perf/`.
   - Update `Makefile`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `AGENTS.md`, `DESIGN.md`, `backend/docs/http.md`, `docs/development.md`, `CHANGELOG.md`, and `web-ui/src/docs/content/*.md` (remove all Node runtime requirements and legacy runtime-mode sections).
- **Exit gate:** `make check`, `make launcher-check`, `web-ui` lint/typecheck/tests/build, `make dist` (verifying zero `node` binary in `dist/`), `scripts/smoke-release.py`, and full CI green across Linux, macOS, and Windows.

---

## 6. Key Architecture Decisions

| Decision | Choice | Rationale |
|---|---|---|
| **M0 Doc Cleanup timing** | Execute M0 immediately as PR #1 before M1 begins | Keeps the repo clean and high-signal before introducing workspace crates |
| **LLM provider library (`codeberg-llm`)** | OSS **`genai`** wrapped behind a thin `LlmProvider` trait (+ `DemoProvider`) | Avoids maintaining bespoke Anthropic/OpenAI/Gemini/compat HTTP/SSE protocols while keeping Codeberg decoupled from upstream API churn |
| **MCP client library (`codeberg-mcp`)** | Official OSS **`rmcp`** SDK wrapped behind a narrow `McpConnection` trait | Tracks official MCP protocol revisions (stdio, Streamable HTTP, SSE) without hand-rolling JSON-RPC framing |
| **One-shot CLI (`@codeberg/agent` npm package)** | Retire the npm package and expose one-shot queries via `codeberg ask` backed by `codeberg-d` | Eliminates all Node runtime packaging |
| **Web UI (`agent/web-ui/`)** | Keep React + Vite as a **build-time-only** SPA moved to `web-ui/` in M9 | Zero runtime Node for users without rewriting 660 UI files |
| **Execution parallelism** | Run M0 first, then parallelize M1 (`codeberg-llm`) + M4a (`codeberg-mcp`) + M3 (`web`/`canvas` tools) once M0 workspace scaffolding lands | Maximizes throughput while keeping crate boundaries clean |
