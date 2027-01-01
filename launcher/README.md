# Codeberg launcher

The Go launcher reads configuration, checks dependencies and starts the Rust
backend (`codeberg-d`), which serves both the HTTP API and browser UI while
indexing in the background. The launcher stops it cleanly when the session ends.

One launcher at a time can run against a home directory. The launcher holds
an exclusive lock (directory `flock` on Unix, `.home.lock` via `LockFileEx` on
Windows) until shutdown or update restart. Use local storage and separate homes
and ports for independent instances. Direct component launches and older
launchers do not participate.

## Install a prebuilt release

```sh
curl -fsSL https://github.com/Midwayne/codeberg/releases/latest/download/install.sh | sh
codeberg
```

Requires a published release for macOS 14+ (arm64/x64) or Linux x64 with glibc
(Ubuntu 22.04+). The checksum-verified bundle includes `codeberg-d`, the built
web UI, ripgrep, and native libraries — no Node.js, source checkout, or build
tools are needed. The default Python embedding models still need Python 3.10+
with venv/pip; `--embedding jina-onnx` uses bundled ONNX without Python, and
`--no-vector` skips embedding setup and semantic tools.

The installer links `~/.local/bin/codeberg` to a versioned directory under
`~/.local/share/codeberg/releases`. Updates install from the app (below), or stop
Codeberg and re-run it.
Previous packages and `~/.codeberg` data are retained. Override install locations
with `CODEBERG_INSTALL_DIR` and `CODEBERG_BIN_DIR` (absolute paths), or pin a
release with `CODEBERG_VERSION`; set variables on `sh` in the command above.
See [release checklist](../docs/RELEASING.md) for release steps and packaging notes.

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
stable version skip the check. When started with `--paired-controls-v1`, the
browser server reaches the launcher's search and update bridges over private
loopback ports whose random tokens are handed off once on stdin as a small JSON
object (not via environment variables), so tools and MCP servers it starts
never see them.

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

- **From a source checkout** it builds missing components and runs the backend from `target/release` and serves the browser UI from `web-ui/dist`.

- **From a prebuilt dist**: a packaged directory (`bin/codeberg` next to
  `libexec/` holding `codeberg-d`, `web-ui/dist`, optional `dbmcp`, `lib/`,
  `bin/rg`, and `scripts/`) that `make dist` assembles. Nothing is built — it
  just runs. The launcher finds the payload at `../libexec` relative to its own
  binary, so the tree works wherever it's extracted; a populated dist is
  preferred over a checkout, and you can also point at one with `--dist DIR` /
  `CODEBERG_DIST`. `codeberg doctor` shows which it resolved. Release bundles
  add ripgrep and relocatable native libraries to this tree.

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

Source installations can check `target/release/codeberg-d --capabilities` for compiled ONNX support. Native inference also needs the ONNX Runtime shared library.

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

### Dependencies

See [developer setup](../docs/development.md) for source prerequisites.
Prebuilt releases include the backend, web UI, ripgrep and ONNX Runtime.
File tools work during scanning. Symbol and graph tools become available
before embeddings finish. Use `--verbose` to see backend startup output.

## Configuring

Config is resolved from four layers, **highest precedence first**:

1. CLI flags (`--root`, `--no-index`, `--verbose`, `--model`, `--port`, `--no-vector`, …)
2. process environment (`CODEBERG_NO_INDEX`, `CODEBERG_MODEL`, `ANTHROPIC_API_KEY`, …)
3. `~/.codeberg/config` (KEY=VALUE; same names as the env vars). See
   [`launcher/internal/config/config.example`](internal/config/config.example) for every supported key.
4. built-in defaults

The launcher assembles **daemon-scope** settings (`CBERG_MODEL` embedding model,
`CBERG_INDEX_PATH`, `CODEBERG_HTTP_PORT`, etc.) and **agent-scope** settings
(`CODEBERG_MODEL` LLM, `CODEBERG_WEB_PORT`, tool switches, provider API keys)
and merges them via `StandaloneDaemonEnv` into the single `codeberg-d`
standalone process.

To switch chat and background-learning models without restarting, define
[`~/.codeberg/models.yml`](../web-ui/src/docs/content/models.md) and use the browser's top-right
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
> the embedding model requires a daemon restart because the backend reads them at
> startup.

## Commands

| Command | Does |
|---|---|
| `codeberg` / `codeberg run` | bootstrap if needed, then boot daemon + browser UI |
| `codeberg <dir>` | shorthand for `--root <dir>` |
| `codeberg --no-index` | one-off run: build no vector index |
| `codeberg --no-vector` | skip embedding setup and semantic tools; keep file, symbol, and graph tools |
| `codeberg --vector` | enable embeddings for this launch, overriding a saved disabled mode |
| `codeberg --verbose` | show component checks and backend logs while starting |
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
[projects guide](../web-ui/src/docs/content/projects.md) for repo keys,
cross-repo search, and project management.

```sh
codeberg ~/proj-a                       # one directory
codeberg --root ~/proj-a,~/proj-b       # both, searched combined
codeberg ~/scratch --no-index           # try a directory without a vector index
```

## Index storage

See [storage guide](../web-ui/src/docs/content/storage.md) for the
embedding cache layout. Preview managed files with `codeberg clean-index --dry-run`.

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

The source checkout and its build artifacts (`target`, `web-ui/dist`) are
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
