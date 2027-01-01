Start with the error the app shows, then the matching log. Run `codeberg doctor` to check components and toolchains.

## Codeberg shows only the docs

A workspace title can load before a model is ready. If you see the setup checklist, add the missing settings, such as `OPENAI_API_KEY`, to start chatting.

1. Run `codeberg config edit`, add the listed lines, and save.
2. Stop Codeberg with **Ctrl+C**, start it again, and choose **Check again**.

Settings are read at startup, so **Check again** only sees changes after a restart.

## Models are unavailable

1. Check `CODEBERG_MODEL` or `models.yml` and the provider key. A catalog entry needs a valid window and effort list.
2. Fix it with `codeberg config edit` and restart.
3. Remove stale shell exports; they override the config file.

Never paste keys into a chat. See [Models and credentials](/docs/models).

## Chat changes are not saved

Keep the tab open when **Chat changes aren’t saved yet** appears. Make sure Codeberg is running, fix the connection or free disk space, then **Retry save**, which saves without asking the model again. Reloading can lose unsaved work. See [Chats](/docs/chats#recover-a-connection).

## Indexing stays pending or fails

1. Check that the project directory exists and is readable.
2. Read `projects/<id>/logs/indexer.log`; the project panel shows its last message after repeated stops.
3. Fix the cause, restart if config changed, then **Retry**.

```sh
codeberg doctor
codeberg --no-vector
```

`--no-vector` skips embedding setup and keeps text, file, symbol, and graph tools; see [Start without an embedding model](/docs/indexing#start-without-an-embedding-model). A file missing from search may have been skipped; look for `skipped` in the log and see [What gets indexed](/docs/indexing#what-gets-indexed).

::: details Embedding setup fails
| Model | Check | Retry |
| --- | --- | --- |
| EmbeddingGemma 2 | Python 3.10+, venv/pip, network, several GB free | `codeberg build --embedding embeddinggemma-2` |
| EmbeddingGemma MLX | The same, on Apple Silicon | `codeberg build --embedding embeddinggemma-2-fp32-mlx` |
| Jina ONNX | Release packages bundle ONNX Runtime. Source installs need it via Homebrew, or `ONNXRUNTIME_ROOT` on Linux | `codeberg build --vector --embedding jina-onnx` |

If ONNX Runtime cannot be loaded, Codeberg reports it at startup and runs without semantic search. Set `ORT_DYLIB_PATH` to the library, or switch models: `codeberg config set CODEBERG_EMBEDDING_MODEL=embeddinggemma-2`.
:::

::: details Slow or stale progress
- Cold indexing and embedding batches can be slow without failing; counts describe one stage.
- For launcher startup timeouts, export `CODEBERG_HEALTH_TIMEOUT=30m` or longer. `codeberg --verbose` shows progress in the terminal; logs are always in `~/.codeberg/logs/`.
- **Could not check project status** retries on its own and keeps the last progress.
- Browsers allow six connections to Codeberg across tabs, and each generating chat holds one. Many running chats make other requests wait.
- If adding, renaming, or deleting a project times out, refresh the list first; it may have worked.
- While the project service restarts, pages keep working from the last known project list.
:::

## An MCP server or skill is missing

Check the selected project and scope in **Settings → MCP servers** or **Skills**; a later definition may override the same name. For MCP, check the server's switch is on, then the JSON, command or URL, environment references, handshake warnings, and logs. For skills, check the skill's switch is on, then the folder, UTF-8 Markdown, name and description, and import errors. Changes apply on the next turn. See [MCP servers](/docs/mcps) and [Skills](/docs/skills).

## Web search settings fail

Turn on **Settings → Tools → Web search** (off by default). If setup fails, toggle it off and on and read `logs/searxng.log`. For broken saved settings, use **Open config directory**, fix or delete `tool-settings.json`, then **Retry**; deleting it resets tool preferences. URL fetching keeps working. See [Web tools](/docs/tools#optional-web-tools).

## Browser Use does not start or finish

| Symptom | Fix |
| --- | --- |
| Requires a vision-enabled model | Declare `inputs: [text, vision]` in `models.yml`; overrides must match a declared model. |
| Install uv | Install [uv](https://docs.astral.sh/uv/getting-started/installation/) or set `CODEBERG_BROWSER_UV`. |
| First setup fails | Check network, writable cache folders, Python 3.11+, and Chrome/Chromium. |
| Linux browser fails | Install system libraries, or set `CODEBERG_BROWSER_HEADLESS=true`. |
| Model request fails | Check the key and vision support. |
| Session ID is stale | Sessions end on close or restart; check earlier actions, then start a new task. |
| Task seems stuck | Look at the browser, then **Stop**. Completed actions stay done. |

The switch alone opens no browser, and `CODEBERG_WEB_USE=false` blocks it. See [Browser Use](/docs/browser-use).

## Startup cannot find components

| Install | Fix |
| --- | --- |
| Source | Run `./launcher/install.sh` from the Codeberg checkout and keep its link. |
| Prebuilt | Re-run the installer. If extracting by hand, keep `bin/` and `libexec/` together. |
| Copied binary | The launcher alone lacks the daemon, indexer, and UI; use a full install. |

A failed download or checksum keeps the previous version.

## Standalone web runtime fails to start or answer

In standalone mode (the default on Unix), the launcher checks daemon and agent compatibility before binding ports, and starts `agent/dist/execution.js` only when model work runs. Run `codeberg doctor` to inspect the active runtime mode, daemon capability, and worker bundle.

| Symptom | Cause | Fix |
| --- | --- | --- |
| Daemon lacks `web_standalone` capability | `codeberg-d` is older than the launcher or built on an unsupported platform | Update all components together (`codeberg update` or rebuild), or roll back to `CODEBERG_WEB_RUNTIME=node`. |
| Missing or mismatched `execution.js` bundle | `agent/dist/execution.js` is missing or its digest does not match `agent/dist/web.protocol.json` | Re-run the installer (or `make build-agent` in a source checkout) so the launcher, daemon, and agent match, or switch to `CODEBERG_WEB_RUNTIME=node`. |
| Execution worker fails to start or times out | `node` is missing from `PATH`, the worker failed its startup handshake, or the worker hit its crash restart limit | Run `codeberg doctor`, verify `node` is executable, inspect `logs/daemon.log`, and retry the prompt after fixing the environment. |
| Daemon exits unexpectedly in standalone mode | The browser listener stopped; any in-flight answer was interrupted | Review any partial reply before resubmitting (tools are never replayed automatically), then restart Codeberg or roll back to `node` mode. |

To switch to the always-on Node runtime without losing saved chats:

```sh
codeberg config set CODEBERG_WEB_RUNTIME=node
codeberg
```

If you exported `CODEBERG_WEB_RUNTIME=standalone` (or `daemon`/`lazy`) in your shell, unset it or export `CODEBERG_WEB_RUNTIME=node` in that shell before restarting. See [Web runtime mode](/docs/configuration#web-runtime-mode) and [Switching web runtimes](/docs/storage#switching-web-runtimes).

## An update does not finish

| Situation | Fix |
| --- | --- |
| **Settings → Updates** says **Update failed** | Check your connection, then choose **Try again**. The current version keeps running. |
| The page says Codeberg hasn’t come back | Check the terminal where you ran `codeberg`. If it stopped, run `codeberg` again, then choose **Reload page**. |
| **Update service unavailable** | Restart Codeberg and retry. The browser server rejects redirected updates and responses over 64 KiB. |
| **Invalid restart request** or **Restart request exceeds 4 KB** | Open **Settings → Updates**, check for updates again and confirm the version before restarting. Codeberg rejected the request before contacting the launcher. |
| **Invalid update service response** | Restart Codeberg and check **Settings → Updates** again. Codeberg hides responses that contain private launcher details. |
| **Updates are off** | Development builds and servers started without the `codeberg` command do not update in the app. Update from the terminal. |
| The error names a folder it cannot write to | The install or command directory is read-only. Stop Codeberg and re-run the installer. |

See [Update](/docs/getting-started#update) for terminal updates and rollback.

## A port or browser does not work

Defaults are UI **48088** and daemon **48080**. Stop the other process or pick free ports:

```sh
codeberg --web-port 48090 --port 48081
```

If the browser does not open, use the URL in the terminal. After updating from the terminal, restart and reload tabs. For separate agent runs, match `CODEBERG_DAEMON_URL` to the daemon.

## A search disconnects or a chat is busy

| Situation | Fix |
| --- | --- |
| Disconnected | Three automatic retries, then reopen the chat or **Retry**. |
| Busy in another tab | Reconnect or stop it first. |
| History changed elsewhere | Reload before following up. |
| Stop not confirmed | Reconnect and try again. |
| Partial history will not load | Restore the connection and **Retry**. |
| Codeberg restarted | Review partial output, then ask again. Tools are never replayed. |

A tool start with no saved outcome may have run; check outside effects before retrying. See [Chats](/docs/chats).

## A rated answer was not saved to memory

Usually a newer retry of the question is unrated, or no learning model is set in **Models**. See [Why an answer was not saved](/docs/knowledge#why-an-answer-was-not-saved).

## Find logs

| Folder (in Codeberg home) | Logs |
| --- | --- |
| `logs/` | `daemon.log`, `web.log`, `searxng.log` |
| `projects/<id>/logs/` | `indexer.log`, `agent.log`, learning logs |

Remove keys and private source before sharing logs. Do not delete storage under a running app.
