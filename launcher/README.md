# codeberg launcher

One command to boot the whole code-search stack and drop you into the agent
chat — the way `claude` opens. It builds/downloads whatever is missing, starts
the daemon (which brings up the C indexer), waits for it to be healthy, and
opens the browser chat UI.

```sh
codeberg            # boot everything and open the browser chat
```

The agent runs behind a local HTTP server (`codeberg-web`) and opens the browser
chat at `http://127.0.0.1:48088` — an uncommon high port (not the
much-contended 3000), grouped just past the daemon's 48080. Override it with
`--web-port` / `CODEBERG_WEB_PORT`.

## Why it's a separate component

This `launcher/` is a **standalone Go module**. It does not import any code from
`core/`, `daemon/`, or `agent/` — it only finds their files on disk and runs
them as subprocesses / talks to the daemon over HTTP. That keeps the three
components individually buildable and lets the launcher itself grow into
something deployable on its own (e.g. a cloud entrypoint) later.

## What startup really does

The daemon already **supervises the core**: `codeberg-d` spawns `cberg-index`,
restarts it on crash, and kills it on shutdown. So there are only two processes
to launch — the daemon and the browser UI server — and the launcher manages both:

```
codeberg
  ├─ ensure deps:  cmake, go, node/npm, git; onnxruntime for ONNX embeddings only
  ├─ ensure built: make build-daemon (core+daemon), make build-agent + build-web-ui
  ├─ ensure model: scripts/fetch-model.sh   (vector mode only)
  ├─ start codeberg-d ──spawns──▶ cberg-index      (logs: ~/.codeberg/logs)
  ├─ poll GET /health until ready  (first cold index is slow — up to 15m)
  └─ exec  node agent/dist/web.js, then open the browser
        └─ on exit / SIGTERM ▶ stop daemon ▶ daemon stops the core
```

## Install a prebuilt release

```sh
curl -fsSL https://github.com/Midwayne/codeberg/releases/latest/download/install.sh | sh
codeberg
```

Requires a published release for macOS 14+ (arm64/x64) or Linux x64 with glibc
(Ubuntu 22.04+). The checksum-verified bundle includes Node, ripgrep, and native
libraries. No source checkout or build tools are needed. The default Python
embedding models still need Python 3.10+ with venv/pip; `--embedding jina-onnx`
uses bundled ONNX without Python, and `--no-vector`
skips embedding setup and semantic tools.

The installer links `~/.local/bin/codeberg` to a versioned directory under
`~/.local/share/codeberg/releases`. Updates install from the app (below), or stop
Codeberg and re-run it.
Previous packages and `~/.codeberg` data are retained. Override install locations
with `CODEBERG_INSTALL_DIR` and `CODEBERG_BIN_DIR` (absolute paths), or pin a
release with `CODEBERG_VERSION`; set variables on `sh` in the command above.
See [release packaging](../docs/releases.md) for details and current limitations.

`codeberg` checks GitHub's latest published release in the background when it
starts and every six hours, without delaying startup. For an installer-managed
release (`~/.local/bin/codeberg` linking into `…/releases/<release>/bin`), a newer
stable version is downloaded, checked against `SHA256SUMS`, unpacked beside the
running release, and the command link is switched to it, exactly as the installer
does. The browser UI then offers **Restart to update**: the launcher stops the web
server and daemon, replaces itself with the new release (same arguments and
terminal), and the open page reloads without opening a new tab. Without a restart,
the next `codeberg` run uses the new version. Checks continue while an update
waits; a newer release downloads behind it and replaces it once verified, and
the waiting one stays available to restart into until then. A failed or stalled download keeps the
current version and is reported in **Settings → Updates**. A download has no
overall time limit but fails after a minute without data. Quitting mid-download
removes its staging files, and staging untouched for an hour, as after a
crash, is removed at the next start. Once an update is installed, and in the
background at each start, releases other than the running one and the one the
command points at are removed, unless a running process uses them or one was
needed within the last hour. A running launcher renews a `.last-used` file in
its release, and in one it will restart into, every five minutes; the installer
writes one too. A release without one, from before leases, gets an hour from
when cleanup first sees it. Quitting stops a removal; the next start finishes
it. On a network file system (NFS, SMB, FUSE), where Codeberg on another
machine may share the releases, no release is removed.

A version installed with `CODEBERG_VERSION`, as for a rollback, is pinned in
`releases/.pinned`: the launcher shows newer releases with the installer command
instead of installing them, until the installer runs for the latest release.

Source checkouts and other layouts are never changed automatically: the UI and
terminal show the update command instead. Development builds without a stamped
stable version skip the check. The browser server reaches the launcher through a
private loopback bridge whose random token is passed only in its environment;
the server removes it from its own environment at startup, so tools and MCP
servers it starts never see it.

## Install from source (developer workflow)

```sh
cd launcher
./install.sh            # builds and symlinks `codeberg` into a PATH dir
# or, manually:
go build -o bin/codeberg ./cmd/codeberg
ln -sf "$PWD/bin/codeberg" "$(go env GOPATH)/bin/codeberg"
```

### Source checkout vs. prebuilt install

The launcher runs the same two ways:

- **From a source checkout** (developer flow): it finds the tree with `core/`,
  `daemon/`, `agent/`, builds anything missing, and runs from `core/build/bin` +
  `agent/dist`.
- **From a prebuilt dist**: a packaged directory (`bin/codeberg` next to
  `libexec/` holding the binaries, agent bundle + `node_modules`, and `scripts/`)
  that `make dist` assembles. Nothing is built — it just runs. The launcher finds
  the payload at `../libexec` relative to its own binary, so the tree works
  wherever it's extracted; a populated dist is preferred over a checkout, and you
  can also point at one with `--dist DIR` / `CODEBERG_DIST`. `codeberg doctor`
  shows which it resolved. Release bundles add Node, ripgrep, and relocatable native libraries to this tree.

## First run

```sh
codeberg config init    # writes a starter ~/.codeberg/config (from config.example)
# edit it: set CODEBERG_MODEL (provider:model) and the matching API key
#          (ANTHROPIC_API_KEY / OPENAI_API_KEY / …)
codeberg                # builds anything missing, downloads the model, opens chat
```

No repository environment variable is required for a normal install.
With no startup root, Codeberg restores saved projects or shows **Add a project
to get started**. Choose a folder in the browser to begin. `--root` remains an
optional way to preselect a repository. Component files are
located automatically from the installed payload or source checkout; use
`launcher/install.sh` for a source installation on PATH.

On the very first `codeberg`, expect a one-time build of the components and an
embedding runtime and model download (skip embedding setup with `--no-vector`
for chunk-only mode). Both are cached afterwards — **the model is downloaded once**
into `~/.codeberg/models/` (not the repo), so it is reused across repo rebuilds,
re-clones, and multiple checkouts and is **never re-pulled** while it is present.

### Start without embeddings

```sh
codeberg --no-vector                          # this launch only
codeberg config set CODEBERG_VECTOR=false     # save as the default
codeberg                                     # use the saved mode
```

`--no-vector` skips embedding selection, downloads, workers, and ONNX prerequisite
checks. This mode omits `search_code`,
`hybrid_search`, and experimental `search_bundle` from the agent; the daemon also
omits `search`. Exact-text and file tools remain usable, and symbol, outline,
chunk, and graph tools become usable as parsing completes. The same mode applies
to projects added or activated later.

Existing embedding files and vector indexes are retained. Chat still needs its
own configured model, and optional web search or MCP servers keep their runtime
requirements. To restore embeddings, restart with `codeberg --vector`, or save
`CODEBERG_VECTOR=true` and restart. Normal embedding setup then applies.

Source installations check the existing indexer's ONNX capability when selecting
Jina and rebuild it if needed, including after a `--no-vector` build. Homebrew can
install ONNX Runtime on macOS; on Linux, install it and export `ONNXRUNTIME_ROOT`
to its installation prefix. If the rebuilt indexer still lacks ONNX support, a
normal run continues without semantic search and prints recovery steps; an
explicit `codeberg build --vector --embedding jina-onnx` fails with the reason.

### Embedding model choice

On a fresh interactive install, the launcher asks which embedding model to use
**before downloading it**; select its number and press Enter. The default is
**EmbeddingGemma 2**, using only the text encoder in **FP32** through Sentence
Transformers on CPU/CUDA, or **MLX on Apple Silicon** (the Mac default).
Existing model selections and Jina installations retain their model and index.
Qwen selections also offer **4B** and MLX **BF16**, plus smaller 8-bit/4-bit downloads.
For a non-interactive install or a later switch, use `--embedding` with a model
ID such as `embeddinggemma-2-fp32-mlx`, `embeddinggemma-2`, `qwen3-fp16-mlx`, `qwen3-bf16-mlx`, `qwen3-4b-fp16-mlx`,
`qwen3-4b-bf16-mlx`, `qwen3-fp16-llama`, `qwen3-4b-fp16-llama`, or
`jina-onnx`. Save a choice with
`codeberg config set CODEBERG_EMBEDDING_MODEL=embeddinggemma-2`.

EmbeddingGemma 2 needs Python **3.10+** with venv/pip. For Sentence Transformers, the launcher installs
Sentence Transformers 6.1.0, Transformers 5.19.0, PyTorch, and processor dependencies in
`~/.codeberg/embeddinggemma-venv`, downloads `google/embeddinggemma-2`, then saves
only the text encoder and embedding modules locally in FP32. Allow several GB
of disk space for packages, the Hub cache, and saved model (about 1.1 GB of FP32
text weights). Inference runs locally on CPU, including Apple Silicon, or CUDA;
every device uses FP32. ONNX and llama.cpp are not needed for this model.

The Apple Silicon option, `embeddinggemma-2-fp32-mlx`, uses MLX-VLM 0.7.8 in
`~/.codeberg/embeddinggemma-mlx-venv`. It converts Google's original checkpoint
to unquantized FP32, disabling and dropping vision/audio encoders before saving
the text model. Both conversion and inference use FP32. It has its own model
and index directories, so switching preserves the Sentence Transformers cache.
Saved choices remain in use until changed explicitly.

Codeberg uses 768d normalized vectors, an 8,192-token limit, and separate
`CodeRetrieval` query / `Document` prompts. Image/audio/video inputs are not
exposed. See [Google's model card](https://huggingface.co/google/embeddinggemma-2).

MLX is prepared in a managed Python virtual environment; llama.cpp requires
`llama-server` on PATH (or `CBERG_LLAMA_SERVER=/path/to/llama-server`). The Qwen
FP16/BF16 0.6B weights are ~1.2 GB and 4B weights ~8 GB; the quantized
alternatives use less space and memory. A model switch creates a separate index and sidecars
under `~/.codeberg/index/<model-id>/`, so the first search re-embeds the source
tree; switching back reuses the previous index. The original Jina index remains
at `~/.codeberg/index/codeberg.usearch.*`. An explicitly configured
`CBERG_INDEX_PATH` is also suffixed by the selected non-Jina model ID.

### Dependencies (auto-installed)

The build needs a C toolchain + `make`, **CMake**, **Go** ≥ 1.27, **Node** ≥ 22
+ npm, and `git`. **ONNX Runtime** is needed only for ONNX embeddings. Before
building, the launcher checks each and installs the missing ones through the host
package manager — **Homebrew** on macOS, **apt** on Linux (apt's Go is usually
too old, so install Go from [go.dev/dl](https://go.dev/dl/); an older Go works if
it may fetch the required toolchain, i.e. `GOTOOLCHAIN` is not `local`.
`onnxruntime` is not in apt; install a
[release](https://github.com/microsoft/onnxruntime/releases) and set
`ONNXRUNTIME_ROOT`). The core can build without ONNX, so a missing ONNX
runtime only warns; the other build dependencies are required. ONNX checks are skipped when embeddings
are disabled or the selected model uses another runtime. `codeberg doctor` lists
what's present.

Set `CODEBERG_SKIP_DEP_INSTALL=1` to check-and-report without installing (e.g. on
a locked-down host where you manage packages yourself).

`web_search` needs a separate, optional Python 3 preflight (`deps.EnsurePython`,
only run when web tools are enabled): it checks for a *working pip*, not just a
`python3` binary — on Debian/Ubuntu, `python3-venv` alone leaves `ensurepip`
without its bundled wheels, so a venv built from the bare system python3 has no
pip until `python3-pip` is installed too. The launcher installs both on apt
hosts automatically; Homebrew's `python` formula bundles pip already. See the
[repo README's prerequisites table](../README.md#prerequisites) for the full
dependency list.

### First index can be slow

The daemon only serves `/health` after the indexer has chunked and **embedded**
the whole tree, and a *cold* first index of a large repo can run several minutes.
The launcher waits up to **15 minutes** (it used to be 6, which a big repo would
blow past, forcing a second run). For an exceptionally large tree, raise it:

```sh
CODEBERG_HEALTH_TIMEOUT=30m codeberg     # any Go duration, e.g. 45m
```

During the wait the terminal shows the version and a one-line progress spinner,
then the browser URL; update notices still appear. Run `codeberg --verbose` (or
set `CODEBERG_VERBOSE=true`) to list component checks and stream live indexing
progress instead. Non-interactive output prints plain lines. The launcher
appends logs across runs under `~/.codeberg/logs/` (or `$CODEBERG_HOME/logs/`):
`daemon.log` (daemon and mirrored indexer output), `indexer.log` (dedicated C
indexer output), `searxng.log` (managed web search and its install), and
`web.log` (browser UI server and stderr from stdio MCP servers), `agent.log`
(chat turn lifecycle and failures), and `learning-agent.log` (background job
lifecycle and failures). These lifecycle logs contain event metadata, not prompts
or answers. `learning-agent-trace.log` contains redacted knowledge-extraction
requests, model responses and decisions for debugging; it has owner-only
permissions. Subsequent runs warm-start from the persisted index and come up in seconds.

## Configuring

Config is resolved from four layers, **highest precedence first**:

1. CLI flags (`--root`, `--no-index`, `--verbose`, `--model`, `--port`, `--no-vector`, …)
2. process environment (`CODEBERG_NO_INDEX`, `CODEBERG_MODEL`, `ANTHROPIC_API_KEY`, …)
3. `~/.codeberg/config` (KEY=VALUE; same names as the env vars). See
   [`launcher/internal/config/config.example`](internal/config/config.example) for every supported key.
4. built-in defaults

The launcher splits these back into the two scopes the components read —
**daemon scope** (`CBERG_MODEL` embedding model, `CBERG_INDEX_PATH`,
port, socket) and **agent scope** (`CODEBERG_MODEL` LLM, `CODEBERG_DAEMON_URL`, API keys) — and injects each into the right child process.
The daemon never receives the LLM key.

To switch chat and background-learning models without restarting, define
[`~/.codeberg/models.yml`](../docs/models.md) and use the browser's top-right
**Model settings** button. The launcher allows the web shell and **Docs** to open
before model setup. Chat requires a valid model and provider; `CODEBERG_MODEL`
can be omitted when a catalog supplies it. Model and effort choices persist in
`~/.codeberg/model-settings.json`.

Configuration is changeable any time after install — there's no need to
reinstall. Each run reads config fresh and the daemon restarts per session, so a
new root or model is picked up on the next `codeberg`.

When `--root` is supplied, **only** those
directories are indexed — comma-separate several paths to index a fixed set.
Normal startup restores browser projects.

```sh
codeberg config                       # print the resolved config (secrets masked)
codeberg config path                  # where the config file lives
codeberg config get CODEBERG_MODEL    # print one resolved value
codeberg config set CODEBERG_MODEL=openai:gpt-4o   # set keys
codeberg config unset CODEBERG_MODEL   # remove a key
codeberg config edit                  # open the config file in $EDITOR
codeberg doctor                       # toolchains, binaries, model, and config
codeberg --root ~/proj --model anthropic:claude-haiku-4-5   # one-off overrides
```

`config set` upserts in place (uncommenting a template line if present) and
preserves your comments; `config get` prints the fully-resolved value across all
layers. See `codeberg help` for common workflows.

> **Note on editing config inside the chat.** There is no mid-chat `/config`.
> Configuration lives in the file and flags above; changing the startup directory or
> the embedding model requires a daemon restart because the core reads them at
> startup.

## Commands

| Command | Does |
|---|---|
| `codeberg` / `codeberg run` | bootstrap if needed, then boot daemon + browser UI |
| `codeberg <dir>` | shorthand for `--root <dir>` |
| `codeberg --no-index` | one-off run: build no vector index |
| `codeberg --no-vector` | skip embedding setup and semantic tools; keep file, symbol, and graph tools |
| `codeberg --vector` | enable embeddings for this launch, overriding a saved disabled mode |
| `codeberg --verbose` | show component checks and daemon/indexer logs while starting |
| `codeberg build` | force (re)build/download of components and model |
| `codeberg doctor` | toolchain + artifact + config diagnostics |
| `codeberg config` | print resolved config |
| `codeberg config init` | write a starter `~/.codeberg/config` and `mcp.json` |
| `codeberg clean-index` | prune cached per-directory vector indexes |
| `codeberg uninstall` | remove the command; ask before deleting model/data |
| `codeberg version` | print version |
| `codeberg help` | show the command overview, configuration subcommands, and common tasks |

Use `codeberg run --help` (also `codeberg --help`) for startup flags and
`codeberg build --help` for build flags. Currently, launcher flag help prints
usage and exits with status `1`; `codeberg help` exits normally.

## Multi-repo search

Search several repositories together by adding their parent folder as one
project in the browser, or from a terminal with a comma-separated `--root`.
`--no-index` runs a directory as a one-off with no vector index (file tools and
chat still work; semantic search does not). See
[docs/multi-repo.md](../docs/multi-repo.md) for repo keys, cross-repo search
ranking, startup timing, and the underlying architecture.

```sh
codeberg ~/proj-a                       # one directory
codeberg --root ~/proj-a,~/proj-b       # both, searched combined
codeberg ~/scratch --no-index           # try a directory without a vector index
```

## Index storage

Each indexed directory gets its **own** vector index, keyed by a hash of the
resolved root path: the core writes `<CBERG_INDEX_PATH>.<roothash>` plus
`.chunks`/`.manifest` sidecars under `~/.codeberg/index/`. So switching
`--root` never mixes chunks between repos. With several roots, one `cberg-index` process opens **one index per served repo** (sharing a
single embedding model) rather than the one this section originally described
for single-root mode — see [docs/multi-repo.md](../docs/multi-repo.md#architecture-implementation-notes).
Reverting to a previous root reuses its cached embeddings.

Because each root keeps its files indefinitely, browsing many repos accumulates
them. Reclaim the space any time:

```sh
codeberg clean-index --dry-run   # list cached index sets + sizes
codeberg clean-index             # prune them (active repo re-embeds next run)
```

It prunes *all* sets (it can't single out the active one without re-deriving the
core's XXH3 hash); the repo you next open simply rebuilds its index.

## Uninstall

```sh
codeberg uninstall
```

Removes the `codeberg` command from PATH, then **asks separately** before
deleting anything destructive (each prompt defaults to **No**):

- the embedding model + ONNX weights at `~/.codeberg/models` (~160 MB);
- the rest of the launcher data (config, index, logs) under `~/.codeberg`;
- the **system** ONNX runtime — this is a shared Homebrew package the launcher
  did not install, so it is only removed on an interactive yes or with
  `--remove-system-onnx` (and **`--yes` never removes it**).

The source checkout and its build artifacts (`core/build`, `agent/dist`) are
left intact — run `make clean` to remove those. Flags: `--yes` (assume yes for
the launcher's own assets, for scripts), `--home DIR`, `--remove-system-onnx`.

## Layout

```
launcher/
  cmd/codeberg/              CLI dispatch (main.go), shared flags (flags.go),
                             one file per command, and the help text (usage.go)
  internal/paths/            repo + home directory discovery
  internal/registry/         resolves --root directories into keyed roots
  internal/config/           four-layer config resolution + template
  internal/deps/             toolchain/library preflight + auto-install (brew/apt)
  internal/bootstrap/        build/download components and model
  internal/run/              daemon start, /health wait, browser UI, teardown
```
