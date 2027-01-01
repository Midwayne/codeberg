Most people only need a chat model and its key. Everything here is optional.

## Set a value in the right place

Each table says where its values go:

::: tabs
== Config or environment
Save it once; it applies from the next start:

```sh
codeberg config set CODEBERG_WEB_PORT=48088
codeberg config get CODEBERG_WEB_PORT
codeberg config unset CODEBERG_WEB_PORT
```
== Environment only
Export it in the shell that starts Codeberg:

```sh
CODEBERG_CONTEXT_WINDOW=32768 codeberg
```

Saving these in the config file has no effect.
:::

Use `true`/`false`, plain integers, and absolute paths. The config file is literal text, not a shell script. Restart after changing startup values. See [Configuration](/docs/configuration) for precedence.

## Home, projects, and startup

**Config or environment**, except `CODEBERG_HOME`: set it in the environment or with `--home`.

| Variable | Default | Changes |
| --- | --- | --- |
| `CODEBERG_HOME` | `~/.codeberg` | Where config, models, catalog, and data live. Does not move existing data. |
| `CODEBERG_NO_INDEX` | `false` | Skip vector indexing for this launch. |
| `CODEBERG_VERBOSE` | `false` | Show component checks and live logs, like `--verbose`. |
| `CODEBERG_REPO` | — | Codeberg's own checkout, if not found. Not your project. |
| `CODEBERG_DIST` | — | Run a prebuilt payload directory instead of building. |

## Chat models and credentials

**Config or environment.** You only need the key for the provider you use.

| Variable | Default | Changes |
| --- | --- | --- |
| `CODEBERG_MODEL` | — | Chat `provider:model`. A `models.yml` catalog can replace it. |
| `OPENAI_API_KEY` | Secret | `openai` provider. |
| `ANTHROPIC_API_KEY` | Secret | `anthropic` provider. |
| `GOOGLE_GENERATIVE_AI_API_KEY` | Secret | `google` provider. |
| `TYPESAFE_API_KEY`, `OPENROUTER_API_KEY` | Secret | Decision models. |
| `CLOUDFLARE_API_TOKEN` | Secret | Cloudflare decisions endpoint. |

See [Models and credentials](/docs/models).

## Context and tool calling

**Environment only.** A catalog `context_window` or `tier` wins over these.

| Variable | Default | Changes |
| --- | --- | --- |
| `CODEBERG_CONTEXT_WINDOW` | Inferred | The model's hard window, when it cannot be inferred. |
| `CODEBERG_SUMMARY_CONTEXT_WINDOW` | Inferred | Window of a separate CLI summary model. |
| `CODEBERG_CONTEXT_BUDGET` | `200000` | Working ceiling, capped by the window. |
| `CODEBERG_MODEL_TIER` | `standard` | `light` for models without a catalog `tier`. See [Tune a model](/docs/models#tune-a-model-for-smaller-budgets). |
| `CODEBERG_TOOL_BATCH` | Off | Offer `batch` to models that return one call at a time. Up to eight independent lookups can run together. Compatible daemon lookups share a request and keep separate timeouts. |
| `CODEBERG_SUBAGENT_MAX_STEPS` | Unset | Steps before a subagent must report, marked `incomplete`. At least `2`. |
| `CODEBERG_MAX_TURN_STEPS` | Unset | Steps per chat turn; the last must answer without tools. At least `2`. |
| `CODEBERG_MODEL_REQUEST_TIMEOUT_MS` | `600000` | Wait for a model to start responding. |
| `CODEBERG_MODEL_IDLE_TIMEOUT_MS` | `300000` | Silence allowed mid-stream. Steady output is never cut off. |
| `CODEBERG_MODEL_TIMEOUT_RETRIES` | `3` | Retries for requests that timed out before any output. |
| `CODEBERG_TOOL_TIMEOUT_MS` | `600000` | Limit per ordinary tool call; `0` turns it off. Scripts, Browser Use, subagents, and background jobs have none. |
| `CODEBERG_SEARCH_BUNDLE_USE` | `false` | Experimental `search_bundle`; needs embeddings. |
| `CODEBERG_PROACTIVE_USE` | `false` | Starting value of **Settings → Tools → Keep working while jobs run**; the saved switch wins. See [Keep working while a job runs](/docs/tools#keep-working-while-a-job-runs). |
| `CODEBERG_PROACTIVE_TOKENS` | `4096` | Output tokens the agent spends per wait before it may sleep; `256`–`32768`. |
| `CODEBERG_CODEBASE_STUDY_TOKENS` | `16384` | Output tokens one [codebase study](/docs/knowledge#study-the-codebase-before-you-ask) spends exploring; `1024`–`131072`. |

Turns and subagents have no overall time limit; they run until they answer or you press **Stop**.

## Local services and ports

**Config or environment.** Everything binds to loopback, so a port is never exposed to other machines.

| Variable | Default | Changes |
| --- | --- | --- |
| `CODEBERG_WEB_PORT` | `48088` | Browser UI. |
| `CODEBERG_WEB_RUNTIME` | `node` | Browser runtime mode: `node` (default), `rust` (Unix daemon proxy to Node over a private socket), or `standalone` (Unix daemon serves the UI and local APIs directly and starts Node only for model execution). |
| `CODEBERG_EXECUTION_IDLE_MS` | `300000` | In `standalone` mode, milliseconds of inactivity before the idle Node execution worker shuts down; `0` keeps it running. |
| `CODEBERG_HTTP_PORT` | `48080` | Daemon API (`8080` for direct `codeberg-d`). |
| `CODEBERG_DAEMON_URL` | `http://127.0.0.1:<port>` | Daemon used by the agent. |
| `CBERG_POLL_MS` | `1000` | How often an idle indexer wakes for housekeeping, in milliseconds. |
| `CBERG_RESCAN_MS` | `600000` (`60000` if watching is unavailable or incomplete) | Interval for full fallback scans that catch changes file events missed. Ordinary edits do not reset the interval. Watcher overflow or errors trigger an immediate rescan. |
| `CBERG_MAX_FILE_BYTES` | `1048576` | Largest file indexed; `0` removes the limit. See [What gets indexed](/docs/indexing#what-gets-indexed). |
| `CODEBERG_GIT_PULL_INTERVAL_SEC` | Off | Periodically `git pull` served roots. |
| `CODEBERG_GIT_DIR` | — | Pull this checkout instead of the project root that contains it. |

::: details Try the standalone or Rust web runtime

Use a matching launcher, daemon, and agent build. Stop Codeberg, then try one launch:

```sh
CODEBERG_WEB_RUNTIME=standalone codeberg
```

In `standalone` mode (aliases `daemon` and `lazy` are also accepted), the Rust daemon serves the compiled UI, docs, projects, saved chats, chat search, settings, schedules, and read-only views directly with no background Node process. Node starts on demand (`agent/dist/execution.js`) only when you send a chat message, a scheduled follow-up becomes due, or you generate a custom theme, and exits automatically after `CODEBERG_EXECUTION_IDLE_MS` milliseconds without active turns (default `300000`, five minutes).

In `rust` mode (`CODEBERG_WEB_RUNTIME=rust`), the Rust daemon accepts browser requests and forwards API traffic to an always-on Node server over a private Unix socket. Only set `CODEBERG_WEB_ROOT` to a directory containing public UI files; Rust skips symbolic links inside the UI directory.

The browser URL and both JSON and SQLite chat stores stay compatible across `node`, `rust`, and `standalone` modes. To roll back at any time, stop Codeberg and restart with `CODEBERG_WEB_RUNTIME=node` (or unset the key). See [Web runtime mode](/docs/configuration#web-runtime-mode) and [Troubleshooting](/docs/troubleshooting#standalone-web-runtime-fails-to-start-or-answer).
:::

## Embeddings and vector storage

**Config or environment:**

| Variable | Default | Changes |
| --- | --- | --- |
| `CODEBERG_VECTOR` | `true` | `false` skips embeddings and semantic tools. Restart to change. |
| `CODEBERG_EMBEDDING_MODEL` | `embeddinggemma-2-fp32-mlx` (Apple Silicon), else `embeddinggemma-2` | Embedding model. Existing choices are kept. |
| `CBERG_MODEL` | Resolved | Override the model file, or a custom ONNX path. |
| `CBERG_INDEX_PATH` | Under home | Base path for vector files and sidecars. |

**Config or environment**

| Variable | Default | Changes |
| --- | --- | --- |
| `CBERG_GRAPH` | `true` | Set to `false` to skip graph construction and use lexical references. |
| `CBERG_INDEX_BACKEND` | `usearch` | `qdrant` or `pgvector` (alias `postgres`). |
| `CBERG_INDEX_QUANT` | `i8` | `f32` for full-precision local vectors (`int8` is accepted as `i8`). |
| `CBERG_VECTORDB_URL` / `CBERG_VECTORDB_API_KEY` | — | Qdrant endpoint and key. |
| `CBERG_POSTGRES_URL` | — | PostgreSQL with pgvector. |
| `CBERG_EMBED_IDLE_SECONDS` | `300` | Unload an idle model; `0` keeps it loaded (max `86400`). |
| `CBERG_EMBED_THREADS` | `2` | ONNX thread limit. |
| `CBERG_EMBED_BATCH` | `16` | ONNX batch size, `1`–`1024`. |
| `CBERG_EMBED_COREML` | Off | `1`, `true`, `on` or `yes` tries CoreML on Apple; falls back to CPU. |
| `CBERG_EMBED_TIMEOUT_MS` | `300000` | Worker startup and per-batch timeout in milliseconds. |
| `ORT_DYLIB_PATH` | Bundled for releases | Shared library path for native ONNX inference. |

Remote vector stores still need local sidecars and an embedding model. See [Indexing and search](/docs/indexing).

## Web search and URL fetching

Turn search on in **Settings → Tools**; it starts off.

| Variable | Where | Default | Changes |
| --- | --- | --- | --- |
| `CODEBERG_WEB_USE` | Config or env | `true` | Master switch for all web tools. |
| `CODEBERG_SEARXNG_URL` | Config or env | — | Use an existing SearXNG instead of a managed one. |
| `CODEBERG_SEARXNG_PORT` | Config or env | `48089` | Managed SearXNG port. |
| `CODEBERG_WEB_ALLOW_PRIVATE` | Env | `false` | Let `fetch_url` reach localhost and private hosts. |
| `CODEBERG_WEB_MAX_BYTES` | Env | `1500000` | Largest response body. |
| `CODEBERG_WEB_MAX_CHARS` | Env | `20000` | Longest extracted text. |
| `CODEBERG_WEB_TIMEOUT_MS` | Env | `15000` | Request timeout. |
| `CODEBERG_WEB_SEARCH_COUNT` | Env | `6` | Results per search. |

## Browser Use agent

**Environment only.** Turn it on in **Settings → Tools → Browser Use**; see [Browser Use](/docs/browser-use).

| Variable | Default | Changes |
| --- | --- | --- |
| `CODEBERG_BROWSER_MODEL` | Chat model | Separate `openai`, `anthropic`, or `google` model; must declare vision. |
| `CODEBERG_BROWSER_UV` | `uv` on PATH | uv used to run Browser Use (Python >=3.11, <4.0). |
| `CODEBERG_BROWSER_HEADLESS` | `false` | No visible window; for Linux without a desktop. |

Browser Use calls are not counted in Usage. `CODEBERG_WEB_USE=false` also turns it off.

## MCP servers, databases, and learning

**Config or environment.** Setup: [MCP servers](/docs/mcps), [Knowledge](/docs/knowledge), [Learning](/docs/learning), [Script playground](/docs/tools#optional-script-playground).

| Variable | Default | Changes |
| --- | --- | --- |
| `CODEBERG_MCP_USE` | `true` | Load servers from MCP config files. |
| `CODEBERG_MCP_CONFIG` | — | Extra comma-separated `mcp.json` files; later ones win. |
| `CODEBERG_DBMCP_USE` | `false` | Built-in database MCP, independent of `CODEBERG_MCP_USE`. |
| `CODEBERG_DBMCP_SPEC` / `CODEBERG_DBMCP_BIN` | — | Override the database spec or binary. |
| `CODEBERG_LEARNING_USE` | `true` | `false` turns off learning and keeps stored data. |
| `CODEBERG_SCRIPT_USE` | `false` | Offer `run_script`. Not a sandbox. |
| `CODEBERG_SCRIPT_PYTHON` | `python3` | Interpreter for scripts (`python` on Windows). |
| `CODEBERG_SCRIPT_MCP` | — | Servers whose every loaded tool scripts may call. |

> **Extension secrets come from the process environment.** For `${env:MCP_TOKEN}` in `mcp.json` or `${POSTGRES_URI}` in a database spec, export the variable before starting Codeberg. Other secret names saved in config are not forwarded.

## Advanced component and developer settings

**Environment only.** Most installations leave these unset; the launcher supplies several itself.

::: details Advanced variables
| Variable | Applies to | Changes |
| --- | --- | --- |
| `CODEBERG_HEALTH_TIMEOUT` | Launcher | Go duration such as `30m` for indexing readiness; normally at least 15 minutes. |
| `CODEBERG_SKIP_DEP_INSTALL` | Launcher | `1` checks prerequisites without installing. |
| `ONNXRUNTIME_ROOT` | Source builds | Prefix containing the ONNX Runtime shared library under `lib`. |
| `CODEBERG_WEB_ROOT` | Browser listener | Public UI build directory. Set it to an empty string for the embedded chat page. The built-in guide needs the full UI. |
| `PORT` | Agent server | Fallback when `CODEBERG_WEB_PORT` is unset. |
| `CODEBERG_LOG_DIR` | Launcher, agent server | Log directory. |
| `CODEBERG_ROOTS` | Daemon, agent | `key<TAB>absolute-path` lines; normally generated. |
| `CBERG_EMBED_BACKEND` | Backend | `onnx`, `mlx`, `gemma-mlx`, `llama`, or `sentence-transformers`. |
| `CBERG_EMBED_WORKER`, `CBERG_EMBED_PYTHON` | Embedding worker | Worker script and its Python. |
| `CBERG_LLAMA_SERVER` | llama.cpp worker | `llama-server` executable. |
| `VISUAL`, `EDITOR` | `config edit` | Editor; `VISUAL`, then `EDITOR`, then `vi`. |

`CODEBERG_PROJECT_ID`, `CODEBERG_PROJECT_HOME`, `CODEBERG_RESOURCE_ROOT_PID`, `CODEBERG_PICKER_START`, and `CODEBERG_CONFIG_DIRECTORY` are set by the app. Do not add them to config.
:::
