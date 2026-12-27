# Codeberg documentation

The end-user guide is available from **Docs** in the app header, including
before a project or model is configured. Its maintained Markdown sources live
in `agent/web-ui/src/docs/content/`. This directory contains supplemental
developer and technical references.

Start with the [indexing guide](../agent/web-ui/src/docs/content/indexing.md).
The [former indexer](indexer-explained.md) and [search math](search-math.md)
articles describe the previous C implementation.

## Repository layout

| Path                  | Role                                                            |
| --------------------- | --------------------------------------------------------------- |
| [backend/](../backend/) | Rust HTTP server, tools, indexing and search |
| [agent/](../agent/)   | TypeScript ai-sdk agent (browser UI + one-shot CLI) over the daemon API |
| [launcher/](../launcher/) | Standalone `codeberg` CLI — boots the stack, resolves config, manages the repo registry ([launcher/README.md](../launcher/README.md)) |

## Projects

[projects.md](projects.md) covers per-tab project selection, isolated chats and learning, project/global MCPs and skills, indexing, storage and upgrades.

## Multi-repo search

| Document | Description |
|----------|-------------|
| [multi-repo.md](multi-repo.md) | Indexing/searching multiple repos — projects, `--root`, `--no-index`, repo keys, and the underlying architecture |
| [HTTP API](../backend/docs/http.md) | Project routes and repository-scoped tools |
| [Rust backend](../backend/README.md) | Build, model setup and upgrades |

## Agent

| Document | Description |
|----------|-------------|
| [agent/README.md](../agent/README.md) | CLI, web UI, providers, daemon client |
| [agent/web-ui/README.md](../agent/web-ui/README.md) | React chat SPA development |
| [Daemon runtime migration](daemon-runtime-plan.md) | Incremental plan, verification gates and change history for running Node on demand |
| [Earlier performance plan](performance-plan.md) and [agent rewrite](agent-rewrite-plan.md) | Benchmarks, completed work and rejected experiments |
| [agent-accuracy.md](agent-accuracy.md) | Retrieval quality & eval roadmap |
| [continuous-learning.md](continuous-learning.md) | Graded interactions, durable jobs, knowledge extraction, retrieval, and dataset export |
| [models.md](models.md) | Browser model catalog, per-model efforts/context windows, and persistent chat/learning selections |
| [settings.md](settings.md) | Resource monitoring, one-hour usage history, and age-filtered chat/training/knowledge cleanup |
| [canvas.md](canvas.md) | Optional local Excalidraw canvas shared by the agent and user |
| [mcp.md](mcp.md) | Cursor-compatible MCP server config (`mcp.json`) |

## Knowledge graph

See the [graph implementation](../backend/src/index/graph/mod.rs) and
[graph quality scenarios](../backend/tests/fixtures/graph_quality/cases.txt).

## Developer setup

[development.md](development.md) covers prerequisites, source installation,
component builds, configuration, verification, and indexing roots.

## Project governance

| Document | Description |
|----------|-------------|
| [../CONTRIBUTING.md](../CONTRIBUTING.md) | How to build, test, and submit changes |
| [../CHANGELOG.md](../CHANGELOG.md) | Notable changes by version |
| [../SECURITY.md](../SECURITY.md) | Vulnerability reporting |
| [../CODE_OF_CONDUCT.md](../CODE_OF_CONDUCT.md) | Community standards |
| [RELEASING.md](RELEASING.md) | Version bumps and tags |
| [../VERSION](../VERSION) | Current release version |
