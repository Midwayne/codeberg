# Codeberg documentation

The end-user guide is available from **Docs** in the app header, including
before a project or model is configured. Its canonical Markdown sources live
in [`web-ui/src/docs/content/`](../web-ui/src/docs/content/).
This directory holds concise developer and engineering references.

## Repository layout

| Path | Role |
|------|------|
| [`backend/`](../backend/) | Rust daemon (`codeberg-d`) — HTTP/SSE server, tools, indexing, search, storage, and native browser/agent runtime ([backend/README.md](../backend/README.md)) |
| [`crates/`](../crates/) | Rust workspace crates for LLM providers, agent loop/tools, MCP client, and learning |
| [`web-ui/`](../web-ui/) | Static React browser SPA (Node.js is build-time-only; served by `codeberg-d`) |
| [`launcher/`](../launcher/) | Standalone `codeberg` CLI — installs, configures, supervises, and updates Codeberg ([launcher/README.md](../launcher/README.md)) |
| [`training/`](../training/) | Optional standalone embedding fine-tuning ([training/README.md](../training/README.md)) |

## Engineering references

| Document | Description |
|----------|-------------|
| [development.md](development.md) | Prerequisites, source build, configuration, and verification commands |
| [rust-migration-plan.md](rust-migration-plan.md) | Migration roadmap (`M0`–`M9`) to native Rust with zero runtime Node |
| [HTTP API](../backend/docs/http.md) | Daemon and browser HTTP/SSE endpoints and repository-scoped tools |
| [Test coverage](../backend/docs/test-coverage.md) | Rust backend test map |
| [Graph quality fixtures](../backend/tests/fixtures/graph_quality/README.md) | Multi-language symbol and call-graph regression suite |
| [DESIGN.md](../DESIGN.md) | Web UI design system and semantic theme conventions |
| [RELEASING.md](RELEASING.md) | Version bumps, tags, and release publishing |

## User guide (canonical sources)

- [Getting started](../web-ui/src/docs/content/getting-started.md)
- [Projects](../web-ui/src/docs/content/projects.md) and [Indexing](../web-ui/src/docs/content/indexing.md)
- [Models](../web-ui/src/docs/content/models.md), [Configuration](../web-ui/src/docs/content/configuration.md), and [Environment](../web-ui/src/docs/content/environment.md)
- [Tools](../web-ui/src/docs/content/tools.md), [MCP servers](../web-ui/src/docs/content/mcps.md), [Skills](../web-ui/src/docs/content/skills.md), and [Browser Use](../web-ui/src/docs/content/browser-use.md)
- [Knowledge](../web-ui/src/docs/content/knowledge.md), [Learning](../web-ui/src/docs/content/learning.md), and [Evaluations](../web-ui/src/docs/content/evaluations.md)
- [Chats](../web-ui/src/docs/content/chats.md), [Storage](../web-ui/src/docs/content/storage.md), and [Troubleshooting](../web-ui/src/docs/content/troubleshooting.md)

## Project governance

| Document | Description |
|----------|-------------|
| [../CONTRIBUTING.md](../CONTRIBUTING.md) | How to build, test, and submit changes |
| [../CHANGELOG.md](../CHANGELOG.md) | User-facing release history |
| [../SECURITY.md](../SECURITY.md) | Vulnerability reporting |
| [../CODE_OF_CONDUCT.md](../CODE_OF_CONDUCT.md) | Community standards |
| [../VERSION](../VERSION) | Current release version |
