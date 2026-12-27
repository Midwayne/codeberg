# Agent Guidelines for Codeberg

Codeberg indexes source trees into semantic chunks, tracks changes incrementally,
embeds vectors, and exposes search via a Rust backend and TypeScript agent.

## Repository layout

| Path | Role |
|------|------|
| `backend/` | Rust `codeberg-d` HTTP API, tools, file watching, embedding and search |
| `launcher/` | Go launcher and installer |
| `agent/` | TypeScript agent and browser app (`codeberg-web`) over the daemon API |
| `training/` | Optional standalone embedding fine-tuning (`finetune.py`); not part of the app, documented in `training/README.md` only |

The HTTP contract lives in `backend/docs/http.md`. Never hardcode repository
paths. Use project catalog roots or explicit path arguments.

## Common commands

| Command | Purpose |
|---------|---------|
| `make submodules` | Initialize the optional database MCP submodule |
| `make build` | Build `target/release/codeberg-d` with ONNX support |
| `make test` | Run Rust tests |
| `make test TEST=<name>` | Filter Rust tests by name |
| `make check` | Check Rust formatting, Clippy and tests |
| `make launcher-check` | Size-lint, vet, and test the Go launcher (`codeberg` CLI) |
| `make build-agent` | `npm install` + build in `agent/` |
| `make agent-test` | Vitest in `agent/` |
| `make agent-check` | Lint, typecheck, test, and build the agent and web UI (install both packages first) |
| `make demo` | Run the full app with a scripted demo agent (no API key) for UI work |
| `make build-dbmcp` | Build the built-in multi-db MCP server (`build/dbmcp`) |
| `make update-dbmcp` | Pull upstream `multi-db-mcp-server` and rebuild |

CI (`.github/workflows/ci.yml`) checks the Rust backend, Go launcher and
TypeScript agent and web UI. Match the relevant layer for local verification.

## Coding standards

- **Test-driven workflow.** Write a failing test for the behavior, implement, refactor.
- **Test value.** Add a test only when it can catch a regression no existing test
  catches. Do not assert that fixed prompt, description, or help-text strings contain
  copied phrases; test conditional assembly instead. Do not replay a behavior per
  provider or through a mocked wrapper when a stronger test already exercises it for
  real. A test's title must match what its assertions check. When removing or merging
  a test, name the remaining test that proves the same behavior and confirm it by
  breaking the production line.
- **Readability and maintainability:** when writing or editing code, add blank
  lines between logical steps and declarations so humans can follow the flow.
  Group related statements, keep validation, setup, processing, and cleanup
  visually distinct, and avoid packing multiple operations onto one line. Apply
  this to production code and tests, and use the language's standard formatter.
  Never remove useful whitespace to meet size limits; extract focused helpers
  and split files by responsibility instead. Readability-only changes must
  preserve functionality.
- **TypeScript agent and web UI:** production functions must be at most 50 lines
  and source files at most 199 lines, including comments and blank lines
  (`npm run lint --prefix agent`; the web UI also supports
  `npm run lint --prefix agent/web-ui`). Write agent and UI code and tests with
  blank lines between logical steps and declarations so they are human-readable
  and maintainable. Group related statements and keep validation, setup, processing,
  and cleanup visually distinct. Avoid packing multiple operations onto one
  line or removing useful whitespace to satisfy the limits; extract focused
  helpers and split files by responsibility instead. Readability-only changes
  must preserve functionality.
- **Rust backend:** keep modules focused on one responsibility and split a
  file rather than letting it grow past roughly 200 lines. Format with
  `cargo fmt` and keep Clippy clean (`make daemon-lint`). API errors carry a
  stable code and an actionable `message`; the agent shows both to the model
  and the user. Use exhaustive `match` on enums.
- **Go launcher:** production files must be at most 199 lines and
  functions at most 50 lines, including comments and blank lines
  (`make launcher-lint`). Methods and anonymous functions count too; test and
  generated files are excluded from size checks. Use `gofmt`, space logical
  steps, and extract focused helpers.
- **Imports:** `use` items at the top of Rust modules; TypeScript imports at module top.
- **Secrets:** never commit API keys, tokens, or model credentials.
- **Terminology:** in user-facing text, a *project* is a directory that can hold
  several repositories. Say "project" or "project directory", never "each
  repository", when you mean a project.
- **Changelog:** keep `CHANGELOG.md` simple. One short line per user-visible
  change under `[Unreleased]`, grouped as Added, Changed, Fixed, or Removed.
  No intros, marketing, internals, file paths, or API endpoints. Users read it
  in the app's **What's new** window.
- **Performance changes need evidence.** Do not land alignment, cache-line,
  packing, SoA/AoS, or allocator “optimizations” on intuition alone. For each
  claimed win: (1) state a falsifiable claim, (2) capture a **baseline** on the
  parent commit with a focused harness or Criterion-style benchmark, (3) apply
  the change, (4) re-run the same benchmark (≥3–5 trials; compare medians),
  (5) run the matching tests (`make check` / layer tests). Keep the change only
  when the median improves outside noise and tests stay green; otherwise revert
  and document the negative result.
- **Daemon runtime migration.** For each change in
  [the migration plan](docs/daemon-runtime-plan.md), include the item ID,
  update its status and append a change log entry in the same PR. Record
  measurements, tests, rollback and next steps, including rejected attempts.

## User-facing documentation

The docs opened from the app header are the end user's setup and usage guide.
Their canonical content is `agent/web-ui/src/docs/content/*.md`, organized by
`agent/web-ui/src/docs/catalog.ts` and served in the built web UI at `/docs`.
These docs must be maintained alongside the implementation, not as an optional
follow-up. When changing models, configuration, MCPs, skills, tools, projects,
indexing, knowledge, learning, storage, or onboarding, update the relevant user-facing
pages in the same change. Keep commands, defaults, examples, UI labels, and
troubleshooting steps accurate; document prerequisites and current limitations.
Explain what users can actually do today rather than planned capabilities.
Keep internal cross-links and headings valid, and verify the docs remain usable
before any project or chat model is configured. Repository/developer references
under `docs/` supplement these pages; they do not replace the in-app guide.

Write the guide for scanning: use short leads, task-focused headings, numbered
steps for setup, fenced examples for copyable input, and tables for choices or
limits. Keep Getting started focused on the first successful question. Put
detailed workflows in linked guides, avoid repeating reference material, and
retain prerequisites, defaults, scope, costs, and recovery steps when shortening.
Keep the main path visible and fold reference detail, limits, and edge cases into
`::: details Title` blocks. Use `::: tabs` (with `== Label` panes) for alternatives
such as providers, `::: checklist` for a multi-step setup path, and `::: cards` for
"next" links. Explain a process with `::: flow Title` (or `::: loop <step> Title`
for a repeating one), one `- Step — explanation` line per step, and embed a
bespoke visualization with `::: diagram <name>` from
`agent/web-ui/src/docs/diagrams/registry.tsx`. Add a diagram only where it explains
something prose cannot; it must honor reduced motion and offer pause. Close every block with `:::`; blocks do not nest and must not contain
`##` headings (see `agent/web-ui/src/docs/blocks.ts`).

Keep the two goals distinct: Knowledge accumulates useful codebase findings so
the agent answers better as Codeberg is used more. Learning collects reviewed
data for custom embedding/LLM post-training, evaluation, and RL environments.
Shared settings and storage do not make these the same capability.

## Cursor Cloud specific instructions

Cloud agents boot from `.cursor/environment.json`. The install hook runs
`make submodules`, `make build`, `make build-dbmcp`, and the agent npm build.

### Environment variables

Add projects in the browser. For advanced direct component runs, pass internal
keyed roots to the daemon or agent:

```bash
export CODEBERG_ROOTS="$(printf 'repo\t%s' "$(git rev-parse --show-toplevel)")"
```

| Variable | Required | Purpose |
|----------|----------|---------|
| `CODEBERG_ROOTS` | No | Internal keyed roots for direct component runs; normal startup uses the UI catalog |
| `CBERG_MODEL` | For vector search | Path to ONNX embedding model |
| `CBERG_INDEX_PATH` | For vector search | embedding cache base path |
| `CBERG_INDEX_BACKEND` | No | `usearch` (default), `qdrant`, or `pgvector` (`postgres` alias) — see `backend/README.md` |
| `CBERG_VECTORDB_URL` | For `qdrant` backend | Qdrant base URL, e.g. `https://cluster.qdrant.io` |
| `CBERG_VECTORDB_API_KEY` | No | Qdrant API key (cloud) |
| `CBERG_POSTGRES_URL` | For `pgvector` backend | PostgreSQL connection string (requires pgvector extension) |
| `CODEBERG_HTTP_PORT` | No | Daemon HTTP port (default `8080`) |
| `CODEBERG_WEB_PORT` | No | Browser UI port for `make run-agent-web` (default `48088`) |
| `CODEBERG_DBMCP_USE` | No | `true` enables the built-in multi-db MCP server (default off). Needs `~/.codeberg/spec.yml` and `make build-dbmcp` |
| `CODEBERG_DBMCP_SPEC` | No | Override path to the database spec (default `$CODEBERG_HOME/spec.yml`) |
| `CODEBERG_DBMCP_BIN` | No | Override path to the `dbmcp` binary |
| `CODEBERG_MODEL` (agent) | For `make run-agent-web` | Provider:model, e.g. `anthropic:claude-haiku-4-5` |
| `ANTHROPIC_API_KEY` / `OPENAI_API_KEY` / `GOOGLE_GENERATIVE_AI_API_KEY` | For agent LLM calls | Matching provider API key |

Add LLM API keys in the [Cursor Cloud Agents secrets dashboard](https://cursor.com/dashboard/cloud-agents)
— do not commit them to the repo.

### Verification by layer

**Rust backend (default)**

```bash
make check
```

**Go launcher**

```bash
make launcher-check
```

**TypeScript agent:**

```bash
npm ci --prefix agent
npm ci --prefix agent/web-ui
make agent-check
```

**End-to-end agent (optional — needs LLM API key in secrets):**

```bash
export CODEBERG_ROOTS="$(printf 'repo\t%s' "$(git rev-parse --show-toplevel)")"
# Terminal 1: daemon (chunk-only mode works without ONNX)
make run-daemon

# Terminal 2: browser app (set CODEBERG_MODEL + API key via secrets or env)
make run-agent-web   # then open http://127.0.0.1:48088
```

### Embedding / ONNX (optional)

Follow the [backend guide](backend/README.md) for ONNX Runtime and real
model checks. Skip the model download unless the task touches embedding,
vector search or embedding tests.

### What to skip in cloud

- Do not fetch the ONNX model or start long-running daemons unless the task
  requires search, embedding, or agent integration.
- Cargo fetches Tree-sitter grammars. Do not vendor them manually.

### Toolchain gotchas (non-Dockerfile VMs)

Some cloud VMs ship **Clang as the default `cc`/`c++`**, which can break native Cargo dependencies with
`cannot find -lstdc++` when it selects the GCC 14 toolchain without
`libstdc++-14-dev`. Force GCC for native dependencies:

```bash
CC=gcc CXX=g++ make build
```

The committed `.cursor/Dockerfile` uses plain Ubuntu 24.04 where defaults are GCC,
so this usually only affects ad-hoc VMs.

**Agent build:** `npm ci` / `npm install` in `agent/` can omit the Rollup native
optional dependency (`@rollup/rollup-linux-x64-gnu`). If `tsup` fails with that
module missing, install it after `npm ci`:

```bash
cd agent && npm ci && npm install @rollup/rollup-linux-x64-gnu --no-save && npm run build
```

`make agent-test` runs `npm install` first and may hit the same issue; run
`npm test` directly once `node_modules` is fixed.

### Running the daemon (chunk-only demo)

```bash
export CODEBERG_ROOTS="$(printf 'repo\t%s' "$(git rev-parse --show-toplevel)")"
make run-daemon   # background in tmux; indexes the supplied keyed roots
curl -s http://127.0.0.1:8080/health
curl -s -X POST http://127.0.0.1:8080/tools/call \
  -H 'Content-Type: application/json' \
  -d '{"name":"grep","args":{"pattern":"chunking","literal":true,"limit":3}}'
curl -s -X POST http://127.0.0.1:8080/tools/call \
  -H 'Content-Type: application/json' \
  -d '{"name":"find_symbol","args":{"name":"graph_enabled"}}'
```

See `backend/docs/http.md` for the HTTP API and tools.
