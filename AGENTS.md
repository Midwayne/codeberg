# Agent Guidelines for Codeberg

Codeberg indexes source trees into semantic chunks, tracks changes incrementally,
embeds vectors, and exposes search, the native agent runtime, and the browser UI
server from a single Rust backend (`codeberg-d`) with a static React SPA.

## Repository layout

| Path | Role |
|------|------|
| `backend/` | Rust `codeberg-d` HTTP/SSE server, tools, file watching, embedding, search, and browser runtime |
| `crates/` | Rust workspace crates (`codeberg-llm`, `codeberg-agent`, `codeberg-mcp`, `codeberg-learning`) |
| `launcher/` | Go launcher and installer |
| `web-ui/` | Static React browser SPA compiled with Vite (Node.js is build-time-only; zero runtime Node) |
| `training/` | Optional standalone embedding fine-tuning (`finetune.py`); documented in `training/README.md` only |

The HTTP contract lives in `backend/docs/http.md`. Never hardcode repository
paths; use project catalog roots or explicit path arguments.

## Common commands

| Command | Purpose |
|---------|---------|
| `make submodules` | Initialize the optional database MCP submodule |
| `make build` | Build `target/release/codeberg-d` with ONNX support |
| `make test` | Run Rust tests |
| `make test TEST=<name>` | Filter Rust tests by name |
| `make check` | Check Rust formatting, Clippy, and tests |
| `make launcher-check` | Size-lint, vet, and test the Go launcher (`codeberg` CLI) |
| `make build-web-ui` | `npm ci` + build static `web-ui/dist` |
| `make web-ui-test` | `npm ci` + Vitest in `web-ui/` |
| `make web-ui-check` | Lint, architecture check, typecheck, test, and build `web-ui/` (install dependencies first) |
| `make run-web` | Run pure-Rust `codeberg-d --web-standalone-v1` serving `web-ui/dist` |
| `make demo` | Run the full app with a scripted demo model (no API key) for UI work |
| `make build-dbmcp` | Build the built-in multi-db MCP server (`build/dbmcp`) |
| `make update-dbmcp` | Pull upstream `multi-db-mcp-server` and rebuild |
| `python3 -m unittest discover -s scripts` | Run Python helper and packaging tests |

CI (`.github/workflows/ci.yml`) checks the Rust workspace (Linux, macOS, Windows),
Go launcher, static web UI, and Python scripts. Match the relevant layer for
local verification.

## Architecture and design principles

- **SOLID and DRY.** Keep modules focused on a single responsibility, depend on
  narrow traits or interfaces, and avoid duplicating domain types or logic across
  modules.
- **Prefer OSS libraries over hand-rolled protocols.** Delegate LLM provider
  protocols to `genai` and MCP protocols to `rmcp`. Use `native-tls` only (never
  `rustls-tls`).
- **Zero runtime Node.js.** Node.js is build-time-only for compiling `web-ui/dist`.
  Never add Node runtime dependencies or bundle `node` in release artifacts.
- **Cross-platform parity.** Support Linux, macOS, and Windows. Isolate
  OS-specific filesystem and process logic behind `backend/src/platform/`. On
  macOS, preserve `fs::canonicalize()` before `SQLITE_OPEN_NOFOLLOW` on validated
  directories.

## Coding standards

- **Test-driven workflow.** Write a failing test for the behavior, implement,
  refactor.
- **Test value.** Add a test only when it catches a regression no existing test
  catches. Do not assert that fixed prompt, description, or help-text strings
  contain copied phrases; test conditional assembly instead. Do not replay a
  behavior per provider or through a mocked wrapper when a stronger test already
  exercises it for real. Match each test title to its assertions. When removing
  or merging a test, name the remaining test that proves the same behavior and
  confirm it by breaking the production line.
- **Readability and whitespace.** Add blank lines between logical steps and
  declarations so humans can follow the flow. Group related statements, keep
  validation, setup, processing, and cleanup visually distinct, and keep one
  statement per line. Apply this to production code and tests, and use each
  language's standard formatter. Never remove useful whitespace to meet size
  limits; extract focused helpers and split files by responsibility instead.
  Readability-only changes must preserve functionality.
- **Rust (`backend/`, `crates/`).** Keep modules focused on one responsibility
  and split files rather than letting them grow past roughly 200 lines. Put `use`
  items at the top of each module. Format with `cargo fmt`, keep Clippy clean
  with `-D warnings` (`make daemon-lint`), return API errors with a stable `code`
  and actionable `message`, and use exhaustive `match` on enums.
- **Go (`launcher/`).** Production files must be at most 199 lines and functions
  at most 50 lines, including comments, blank lines, methods, and anonymous
  functions (`make launcher-lint`). Format with `gofmt`.
- **TypeScript (`web-ui/`).** Organize code feature-first under `src/app/`,
  `src/styles/`, `src/shared/{api,hooks,ui,utils}/`, `src/features/<domain>/`,
  `src/docs/`, and `src/demo/`. Production files must be at most 199 lines and
  functions at most 50 lines, including comments and blank lines. Keep imports at
  module top, use `@/` for cross-directory imports and `./` within a directory
  (no `../*` parent climbs, no `.js` extensions on internal TS imports), avoid
  circular dependencies, and never import `src/features/`, `src/app/`,
  `src/docs/`, or `src/demo/` from `src/shared/`. Enforced by ESLint and
  `web-ui/scripts/check-architecture.mjs` via `make web-ui-check`.
- **Security and hygiene.** Never commit API keys, tokens, or model credentials;
  assemble synthetic secret test fixtures dynamically so secret scanners do not
  flag them. Validate filesystem paths against traversal and symlinks
  (`O_NOFOLLOW` on Unix, reparse-point checks on Windows), and enforce SSRF and
  same-origin checks.
- **Terminology.** In user-facing text, a *project* is a directory that can hold
  several repositories. Say "project" or "project directory", never "each
  repository", when you mean a project.
- **Changelog.** Keep `CHANGELOG.md` simple: one short line per user-visible
  change under `[Unreleased]`, grouped as Added, Changed, Fixed, or Removed. No
  intros, marketing, internals, file paths, or API endpoints.
- **Performance changes need evidence.** Do not land alignment, cache-line,
  packing, SoA/AoS, or allocator optimizations on intuition alone. State a
  falsifiable claim, capture a baseline on the parent commit with a focused
  benchmark, apply the change, re-run the same benchmark (3-5+ trials; compare
  medians), and run matching tests. Keep the change only when the median improves
  outside noise and tests stay green; otherwise revert and record the result.

## User-facing documentation

The canonical end-user guide lives in `web-ui/src/docs/content/*.md`, organized
by `web-ui/src/docs/catalog.ts` and served at `/docs`. Update relevant pages in
the same change whenever models, configuration, MCPs, skills, tools, projects,
indexing, knowledge, learning, storage, or onboarding change. Keep commands,
defaults, examples, UI labels, troubleshooting steps, prerequisites, and limits
accurate; document current behavior only, keep cross-links valid, and keep the
guide usable before any project or chat model is configured.

Write for scanning with short leads, task-focused headings, numbered steps,
fenced examples, and tables. Keep Getting started focused on the first
successful question, and fold reference detail or edge cases into
`::: details Title` blocks. Use `::: tabs` (`== Label` panes) for alternatives,
`::: checklist` for multi-step setup, `::: cards` for next links, `::: flow Title`
or `::: loop <step> Title` (`- Step — explanation` lines) for processes, and
`::: diagram <name>` from `web-ui/src/docs/diagrams/registry.tsx` only where a
visual explains what prose cannot (honoring reduced motion and offering pause).
Close every block with `:::`; blocks do not nest and must not contain `##`
headings (see `web-ui/src/docs/blocks.ts`).

Keep **Knowledge** and **Learning** distinct: Knowledge accumulates useful
codebase findings so the agent answers better over time, while Learning collects
reviewed data for custom embedding/LLM post-training, evaluation, and RL
environments. Shared settings and storage do not make them the same capability.

## Environment gotchas

- Do not download ONNX models or start long-running daemons unless the task
  touches embeddings, vector search, or end-to-end integration.
- Cargo fetches Tree-sitter grammars; never vendor them manually.
- On VMs that default to Clang without `libstdc++-14-dev`, force GCC for native
  Cargo builds with `CC=gcc CXX=g++ make build`.
- Pass `CODEBERG_ROOTS` (`printf 'repo\t%s' "$PWD"`) only for direct component
  runs without the browser project catalog.
