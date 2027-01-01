# Codeberg documentation

The end-user guide is available from **Docs** in the app header, including
before a project or model is configured. Its canonical Markdown sources live
in [`agent/web-ui/src/docs/content/`](../agent/web-ui/src/docs/content/).
This directory holds concise developer and engineering references.

## Repository layout

| Path | Role |
|------|------|
| [`backend/`](../backend/) | Rust daemon (`codeberg-d`) — HTTP/SSE server, tools, indexing, search, storage ([backend/README.md](../backend/README.md)) |
| [`agent/`](../agent/) | TypeScript execution worker and React browser SPA (`agent/web-ui/`, migrating to pure Rust per [rust-migration-plan.md](rust-migration-plan.md)) |
| [`launcher/`](../launcher/) | Standalone `codeberg` CLI — installs, configures, supervises, and updates Codeberg ([launcher/README.md](../launcher/README.md)) |
| [`training/`](../training/) | Optional standalone embedding fine-tuning ([training/README.md](../training/README.md)) |

## Engineering references

| Document | Description |
|----------|-------------|
| [development.md](development.md) | Prerequisites, source build, configuration, and verification commands |
| [rust-migration-plan.md](rust-migration-plan.md) | Active roadmap (`M0`–`M9`) to migrate remaining execution to native Rust and retire runtime Node |
| [HTTP API](../backend/docs/http.md) | Daemon and browser HTTP/SSE endpoints and repository-scoped tools |
| [Test coverage](../backend/docs/test-coverage.md) | Rust backend test map |
| [Graph quality fixtures](../backend/tests/fixtures/graph_quality/README.md) | Multi-language symbol and call-graph regression suite |
| [DESIGN.md](../DESIGN.md) | Web UI design system and semantic theme conventions |
| [RELEASING.md](RELEASING.md) | Version bumps, tags, and release publishing |

## User guide (canonical sources)

- [Getting started](../agent/web-ui/src/docs/content/getting-started.md)
- [Projects](../agent/web-ui/src/docs/content/projects.md) and [Indexing](../agent/web-ui/src/docs/content/indexing.md)
- [Models](../agent/web-ui/src/docs/content/models.md), [Configuration](../agent/web-ui/src/docs/content/configuration.md), and [Environment](../agent/web-ui/src/docs/content/environment.md)
- [Tools](../agent/web-ui/src/docs/content/tools.md), [MCP servers](../agent/web-ui/src/docs/content/mcps.md), [Skills](../agent/web-ui/src/docs/content/skills.md), and [Browser Use](../agent/web-ui/src/docs/content/browser-use.md)
- [Knowledge](../agent/web-ui/src/docs/content/knowledge.md), [Learning](../agent/web-ui/src/docs/content/learning.md), and [Evaluations](../agent/web-ui/src/docs/content/evaluations.md)
- [Chats](../agent/web-ui/src/docs/content/chats.md), [Storage](../agent/web-ui/src/docs/content/storage.md), and [Troubleshooting](../agent/web-ui/src/docs/content/troubleshooting.md)

## Project governance

| Document | Description |
|----------|-------------|
| [../CONTRIBUTING.md](../CONTRIBUTING.md) | How to build, test, and submit changes |
| [../CHANGELOG.md](../CHANGELOG.md) | User-facing release history |
| [../SECURITY.md](../SECURITY.md) | Vulnerability reporting |
| [../CODE_OF_CONDUCT.md](../CODE_OF_CONDUCT.md) | Community standards |
| [../VERSION](../VERSION) | Current release version |
