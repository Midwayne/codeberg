## Edit settings

```sh
codeberg config                              # show values, secrets masked
codeberg config edit                         # open in your editor
codeberg config set CODEBERG_WEB_PORT=48088  # save a value
codeberg config unset CODEBERG_WEB_PORT     # remove a value
```

**Settings → Open config directory** opens the folder. The `config` file is literal `KEY=VALUE` lines: `#` comments and `export` prefixes work, `$HOME` is not expanded.

> **Credentials are plain text on disk.** Values are masked on screen, but the file is not encrypted. Keep it private and out of version control.

## Precedence

Highest wins:

1. Command-line flags
2. Process environment
3. The `config` file
4. Built-in defaults

Restart after changing launcher settings. Unsetting a saved key does not clear an exported shell value. Settings saved in the app usually apply to the next request.

::: details Use another home or config file
Choose the home before launch with `codeberg --home /absolute/path` or by exporting `CODEBERG_HOME`. Setting it inside a config file does not move that file. For a one-off file, use `--config /absolute/path/to/config`.
:::

## Common settings

| Setting | Purpose |
| --- | --- |
| `CODEBERG_MODEL` | Chat `provider:model`; optional with a catalog. |
| `CODEBERG_WEB_PORT` | UI port, default `48088`. |
| `CODEBERG_HTTP_PORT` | Daemon port, default `48080` (`8080` for direct `codeberg-d`). |
| `CODEBERG_VECTOR=false` | Start [without embeddings](/docs/indexing#start-without-an-embedding-model). Flag: `--no-vector`. |
| `CODEBERG_EMBEDDING_MODEL` | [Embedding model](/docs/indexing#choose-an-embedding-model). |
| `CODEBERG_WEB_USE=false` | Turn off web search, URL fetching, and Browser Use. |
| `CODEBERG_MCP_USE=false` | Ignore file-configured MCP servers. |
| `CODEBERG_DBMCP_USE=true` | Enable the built-in database MCP. |
| `CODEBERG_LEARNING_USE=false` | Turn off knowledge, history, feedback, and datasets. |
| `CODEBERG_WEB_RUNTIME=standalone` | Opt in to the standalone Rust web listener with on-demand Node execution (Unix). |

Every key is in [Environment variables](/docs/environment).

## Web runtime mode

By default Codeberg runs the browser server in Node (`CODEBERG_WEB_RUNTIME=node`). On Unix you can opt into `standalone` mode so the Rust daemon owns the browser port and all local routes directly, starting Node only when model work runs.

| Mode | Browser listener | When Node runs |
| --- | --- | --- |
| `node` (default) | Node web server | Always while Codeberg runs |
| `rust` | Rust proxy over a private Unix socket | Always while Codeberg runs |
| `standalone` | Rust daemon directly | On demand for chats, due schedules, and theme generation; reclaimed when idle |

To opt in, stop Codeberg, save the setting, and start again:

```sh
codeberg config set CODEBERG_WEB_RUNTIME=standalone
codeberg
```

In `standalone` mode, opening the app, reading these docs, managing projects, browsing or editing saved chats, searching chat history, viewing extensions, usage, saved knowledge, or learning review queues, and running daemon code search start zero Node processes. Once a model turn finishes and no turns remain active, Codeberg waits `CODEBERG_EXECUTION_IDLE_MS` milliseconds (default `300000`, five minutes) and shuts down the idle Node worker cleanly; the next prompt or due schedule starts a fresh worker automatically.

To roll back to the default Node runtime at any time, stop Codeberg and switch back:

```sh
codeberg config set CODEBERG_WEB_RUNTIME=node
codeberg
```

Both JSON and SQLite chat stores stay compatible across all three modes, so switching back preserves saved chats, titles, pins, and history. See [Switching web runtimes](/docs/storage#switching-web-runtimes) and [Troubleshooting](/docs/troubleshooting#standalone-web-runtime-fails-to-start-or-answer).

::: details Prerequisites and tuning for standalone mode
- Requires matching launcher, `codeberg-d` (with `web_standalone` support), and built agent payload (`agent/dist/execution.js`). Run `codeberg doctor` to check compatibility before switching.
- Set `CODEBERG_EXECUTION_IDLE_MS` to adjust idle worker reclamation (for example `60000` for one minute, or `0` to keep the worker running until Codeberg exits).
- `CODEBERG_WEB_RUNTIME=daemon` and `CODEBERG_WEB_RUNTIME=lazy` are accepted as aliases for `standalone`.
- On Windows, keep the default `node` runtime.
:::

## Find commands and flags

| Command | Shows |
| --- | --- |
| `codeberg help` | Commands, config subcommands, common tasks |
| `codeberg --help` | Startup flags such as `--no-vector` |
| `codeberg build --help` | Build flags |

Flag help currently exits with status `1`; `codeberg help` exits normally.

## Editable files

Paths are relative to Codeberg home. **Settings → Projects** shows each project's folder.

| File | Holds | Applies |
| --- | --- | --- |
| `config` | Startup settings and provider keys | After restart |
| `models.yml` | [Models](/docs/models), windows, efforts | When settings reload |
| `mcp.json` | Shared MCP servers | Next turn |
| `skills/` | Skills for all projects (wins over `~/.agents/skills`) | Next turn |
| `projects/<id>/mcp.json` | Project MCP servers | Next turn |
| `projects/<id>/skills/` | Project skills | Next turn |
| `projects/<id>/spec.yml` | Database connections | After restart |

A home-level `spec.yml` is used only for legacy scopes or via `CODEBERG_DBMCP_SPEC`. See [MCP servers](/docs/mcps) and [Skills](/docs/skills) for discovery order.

## App-managed files

Change these through the app, not by hand, while Codeberg runs.

::: details App-managed file list
| Path | Managed by |
| --- | --- |
| `model-settings.json` | **Models** |
| `tool-settings.json` | **Settings → Tools** |
| `projects.json` | **Add project**, **Settings → Projects** |
| `projects/<id>/learning/settings.json` | **Settings → Learning** |
| `projects/<id>/web-sessions/` | Saved chats and runs |
| `projects/<id>/context/`, `learning/`, `canvas/` | Context, knowledge, datasets, drawings |
| `projects/<id>/index/` | Search data |
| `projects/<id>/logs/`, `logs/`, `usage/` | Diagnostics and usage |

Upgraded workspaces may keep home-level data until migration finishes. Use paths from Settings instead of guessing IDs. See [Data and maintenance](/docs/storage).
:::

## Appearance

Choose a theme in **Settings → Appearance**. Graphite is the default. Themes apply at once to chat, settings, and docs, and are saved in this browser.

| Theme | Look |
| --- | --- |
| Graphite, Porcelain | Clean dark and light neutrals |
| Midnight, Aurora | Stars; drifting northern lights |
| Snowfall, Rainfall | Falling snow; rain over a city glow |
| Fireflies, Lanterns | Blinking fireflies; rising lanterns |
| Parchment, Ember | Serif headings; paper grain or a warm glow |
| Phosphor | Monospace, square corners, scanlines |
| Watercolor, Koi Pond, Neon Horizon | Animated scenes that react when you send a message or a reply finishes |

Moving backdrops fade behind messages and the composer so text stays readable. Turn off **Show backdrop** to keep only the colors. Motion stops when your system asks for reduced motion. Themes use fonts on your device, so they vary a little between systems.

### Create a theme

Describe a look and your chat model designs it: colors, fonts, corners, and an optional backdrop with drawn art, particles, or an animated scene.

The model picks fonts for comfortable reading: sans or serif body text, at most two faces besides code, and higher contrast or a slightly larger size over busy backdrops. Name fonts or a size in your description to override, for example "serif headings, rounded body".

1. Add a project and choose a chat model.
2. In **Settings → Appearance**, describe it under **Create a theme**, or pick an idea such as **Synthwave sunset**.
3. Leave **Animated** on for motion. Turn on **Start from** *theme* to build on the current one.
4. Choose **Create theme**. It applies when ready and appears under **Your themes**.

```text
synthwave sunset with a striped sun, a scrolling neon grid, and fireworks when a reply finishes
```

To edit, choose the pencil on a theme, describe the change, and **Apply change**. Use **undo** to step back and **Done** to finish.

::: details What a theme can change
| Area | Changes |
| --- | --- |
| Colors | Background, text, buttons, links, borders, errors |
| Fonts and size | Headings, body, code; 90%–115% text size |
| Header, sidebar, composer | Color, border, backdrop transparency |
| Messages, code blocks | Color, border, corner shape |
| Art and particles | Drawn illustrations at the edges; petals, leaves, embers |
| Scene | An animated program, such as koi or a neon grid |
| Moments | Effects on send, reply finished or failed, new chat |
| Transition | Reveal from your click, blur, wipe, or fade |
| Working loader | Body and accent color of the 3D shape shown while a reply is on its way |
:::

::: details Cost, safety, and limits
- A theme uses a few thousand chat-model tokens, up to about ten thousand with art, recorded in **Usage**. Art can take a minute; **Cancel** stops it.
- Codeberg checks each generated theme: text is made readable, and unusable parts fall back to defaults. Art keeps only shapes, colors, gradients, and gentle motion.
- Scenes run in an isolated frame with no access to chats, settings, storage, or the network. A scene that errors, freezes, or slows the app is replaced by its still backdrop. Scenes need `OffscreenCanvas` support.
- With **Animated** off or reduced motion, scenes draw one still frame and play no moments; themes change instantly.
- Up to 12 themes per browser; they are not shared between browsers. If storage is blocked, changes last until reload.
- If creation fails, check the chat model under **Models**, or reword the description.
:::

### Color the working loader

While a reply is on its way, a small 3D shape turns beside the status text. Each turn of a chat shows a different one: a morphing solid, a twisting column, merging drops, spinning rings, bursting cubes, and twisting plates. Every theme colors it:

| Color | Used for | Default |
| --- | --- | --- |
| Body | The solid itself | A mid-tone between the theme's text and background |
| Accent | The part that lights up as it moves: the drops as they part, the rings as they flip, the top plate | The theme's button color |

So most themes need nothing extra. To choose the colors yourself, name them when you create or edit a theme:

```text
make the loader electric cyan with a hot pink accent
```

```text
keep everything, but give the loader a soft gold body and an amber glow
```

Tips:

- To recolor only the loader, use the pencil on one of your themes, or turn on **Start from** *theme* to build on a built-in one. The rest of the theme stays as it is.
- Pick an accent that differs clearly from the body, or the motion highlight is hard to see.
- Codeberg keeps both colors visible against the background: a color too close to the page is nudged toward the text color, and transparency is dropped.
- With reduced motion the loader holds still in its opening pose. Browsers without WebGL show a simple cube in the body color.

## Development env files

In a source checkout, `make run-daemon` reads `backend/.env` and agent targets read `agent/.env`; copy only what you need from `.env.example`. The launcher and standalone daemon do not load these files. `CODEBERG_REPO` points at Codeberg's checkout; add your own code with **Add project**.
