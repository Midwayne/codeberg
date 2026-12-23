# Developer setup

This guide covers building and running Codeberg from source. For the prebuilt
installer, see the [README](../README.md#install).

## Prerequisites

Install stable Rust with Cargo, a C/C++ toolchain, Git and Make. On Linux,
install pkg-config and libssl-dev. Native libraries for parsing and vector
search build through Cargo. The launcher and database MCP server use Go 1.27+.
The agent and web UI require Node.js 22+ and npm. Install ripgrep for text search.

For native embeddings, set `ORT_DYLIB_PATH` to the ONNX Runtime 1.22 shared
library. Python-backed models need Python with venv and pip. See the
[backend guide](../backend/README.md) for standalone setup and model tests.

## Clone and run

Install Git and Go 1.27+ first so you can clone the repository and build the
launcher:

```sh
git clone https://github.com/Midwayne/codeberg.git
cd codeberg
./launcher/install.sh
codeberg
```

The launcher builds missing components, opens the browser UI, and manages its
local processes. Its source dependency check can install missing packages using
Homebrew or apt. Building directly with `make` requires installing prerequisites
yourself. Set `CODEBERG_SKIP_DEP_INSTALL=1` to check dependencies without installing
them. `codeberg doctor` reports the detected setup.

If the install script cannot find a writable directory on PATH, it prints the
launcher location and symlink instructions. You can also run it directly from
the checkout:

```sh
./launcher/bin/codeberg
```

In the browser, add a project and configure a chat model and its provider
credentials. For a first run without embedding downloads, use
`codeberg --no-vector`. Save `CODEBERG_VECTOR=false` to make that the default;
restart with `--vector` to enable embeddings for one run.

## Build components manually

```sh
make build          # target/release/codeberg-d with ONNX support
make build-agent
make build-web-ui
make dist           # full relocatable installation including the launcher
```

Only the database MCP build needs the remaining Git submodule. Its build
target initializes the submodule automatically.

## Configuration and direct component runs

`codeberg config init` writes a minimal starter `~/.codeberg/config`.
The [full configuration example](../launcher/internal/config/config.example)
lists launcher, daemon, and agent settings and their precedence.

For development without the launcher, `make run-daemon` loads `backend/.env` and
`make run-agent` / `make run-agent-web` load `agent/.env`. Start from
[backend/.env.example](../backend/.env.example) and
[agent/.env.example](../agent/.env.example). Keep provider credentials in the
agent configuration; the daemon does not need them. Do not commit secrets.

For a chunk-only daemon, set `CODEBERG_VECTOR=false` in `backend/.env` or export
it in the shell. This overrides an inherited `CBERG_MODEL`; the daemon omits
`search` and `hybrid_search`, and the agent follows its advertised capabilities.
Supply a keyed repository root in the shell:

```sh
# Terminal 1, from the repository root
export CODEBERG_VECTOR=false
export CODEBERG_ROOTS="$(printf 'repo\t%s' "$(git rev-parse --show-toplevel)")"
make run-daemon
```

Set `CODEBERG_MODEL=provider:model` and the matching credentials in `agent/.env`.
The standalone daemon defaults to port 8080, so set
`CODEBERG_DAEMON_URL=http://127.0.0.1:8080` in `agent/.env`, then run:

```sh
# Terminal 2, from the repository root: start the browser app
make run-agent-web
```

### Demo agent for UI work

`make demo` runs the whole app with a scripted demo agent instead of an LLM, so
UI work needs no API key and costs nothing:

```sh
make demo                 # then open http://127.0.0.1:48190
make demo ARGS=--reset    # start again from an empty demo home
```

It starts a chunk-only daemon, `codeberg-web` with the `demo:agent` model, and
the Vite dev server with hot reload, then adds the repository as a project. Chats,
settings, and projects work as usual and are kept in `build/demo-home`, apart
from `~/.codeberg`. Provider API keys are removed from the demo's environment.
Ctrl+C stops every process it started.

The demo agent thinks for about 1.5 seconds, showing the thinking indicator, greps
the project through the daemon, then streams reasoning and a markdown answer that
quotes the result. Put these words in a message to reach
other states:

| Word | Result |
|------|--------|
| `long` | A reply long enough to scroll |
| `plain` | No tool call |
| `think` | About 10 seconds of thinking instead of 1.5, to study the thinking state |
| `fail` | The model fails, showing the error state |

To see the header's learning indicator, rate an answer that searched the project
(not `plain`) **Solved** or **Mostly correct**. That queues knowledge extraction,
which the demo agent works on for about 5 seconds and then saves nothing.

| Variable | Default | Purpose |
|----------|---------|---------|
| `CODEBERG_DEMO_HOME` | `build/demo-home` | Demo data directory |
| `CODEBERG_DEMO_PROJECT` | repository root | Project directory added on start |
| `CODEBERG_DEMO_PORT` | `48190` | UI port; the daemon and API use the next two |
| `CODEBERG_DEMO_DELAY_MS` | `20` | Pause between streamed chunks, 0–1000; thinking and learning time scale with it |

Each run rebuilds the backend and agent incrementally, and installs the
npm packages if they are missing. Server logs are in `build/demo-home/logs`. To change agent
server code, stop and rerun `make demo`; UI changes reload in place.

For browser hot reload, keep the daemon and agent web server running, then run
`npm run dev --prefix agent/web-ui` in another terminal. Vite proxies API requests
to `http://127.0.0.1:48088`, or to `CODEBERG_API_URL` when set. See the [web UI guide](../agent/web-ui/README.md)
and [UI demo](../agent/web-ui/demo/README.md) for more development options.

## Verification

```sh
make check
make launcher-check
make agent-check   # after npm ci in agent and agent/web-ui
python3 -m unittest discover -s scripts
```

See [backend verification](../backend/README.md#reproduce-the-checks) for live
comparisons, storage providers and ONNX inference. The [project guide](projects.md)
covers index roots and storage. The [HTTP API](../backend/docs/http.md)
documents the boundary between the backend and the agent.
