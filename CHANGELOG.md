# Changelog

Notable changes to Codeberg. Follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/)
and [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Notes before 1.0.0
are in the git history.

## [Unreleased]

### Added

- Unix users can try an experimental Rust web listener while Node continues to serve the app.
- Chat answers can include interactive charts, tables, forms and code search results.
- Local search retrieves matching code excerpts in one request.
- Saved chats can use an optional local SQLite store with indexed text search.

- The Rust backend serves file tools during scanning and symbol tools while embeddings load.
- Release packages include ONNX Runtime, so the Jina model works without a separate install.
- `CBERG_RESCAN_MS` sets how often a full rescan catches changes the file watcher missed.

### Changed

- The Rust backend now runs chat, tools, MCP connections, Knowledge, Learning, and the browser server directly without Node.js at runtime.
- Release packages no longer bundle Node.js, making downloads smaller and removing Node runtime setup.
- Codeberg supports native Windows execution without Unix-only barriers.
- Knowledge watches use project paths directly, and empty Knowledge and evaluation scans skip Git checks.
- The chat list refreshes faster in projects with many saved conversations.
- Large chat histories open faster by loading sidebar rows as you scroll.
- Projects with long chat histories reopen faster after a restart.
- The first page opens faster when many projects are registered.
- Chat prepares short conversations with large attachments faster.
- Checking background jobs in a chat is faster when other chats have many jobs.
- Refreshing scheduled runs is faster after cancelling long-running tasks.
- Batched code lookups share a daemon request even when each tool has its own timeout.
- Reconnecting to searches with large tool results uses less bandwidth.
- Long streamed replies finish saving faster and take less time to restore after a restart.
- Grep, hybrid search and reference lookup include nested repositories and label matches with the owning repository.
- Search, symbol lookup, graph tools, `grep` and reference lookup respond much faster on large projects, including while files are re-indexed.
- Projects become searchable sooner after launch, and saved edits become searchable sooner.
- Projects with long feedback histories start faster when learning is paused.
- Finding references to frequently used names is faster in large projects.
- `find_symbol` lists exact names first, then names that start with the query, then other matches.
- Searching pinned messages is faster in long chats.
- Pinning and unpinning messages is faster in saved JSON chats with large attachments.
- Cleanup previews are faster when recent chats have many saved runs.
- Re-indexing after the first index uses fewer, lower-priority threads so the machine stays responsive.
- Literal searches in large context files are faster when the native worker is unavailable.
- Opening a cited file is faster when a project has many repositories.
- The embedding cache takes half the disk space and is converted on first start without re-embedding.
- Marking a chat as read, renaming it or pinning it is faster for saved JSON chats with large attachments.
- Switching back to a recent branch reuses its embeddings instead of embedding them again.
- Checking a long chat’s title and status is faster with SQLite storage.
- Full fallback rescans run every 10 minutes while file watching works, instead of every minute.
- Training exports are faster when only some answers are approved and evaluation examples are reserved.
- Learning history saves faster when a chat adds many answers at once.
- Knowledge searches are faster when there are no active findings to verify.
- `trace_path` follows at most 16 steps.
- Searching saved chats is faster when they contain large tool outputs or attachments.
- Hidden browser tabs stop polling until they are shown again.
- Large canvases respond faster when dragging shapes or checking for edits.
- Switching chats and opening chat menus is faster with a long sidebar.
- Remote vector stores (Qdrant, pgvector) receive vectors in larger batches.
- Hovering over or tabbing through long date ranges in the usage chart is faster.
- Replies without source citations take less work to display while streaming.
- The launcher and release packages now use one Rust backend. Existing projects rebuild search data on first use. Chats and learning data stay in place.
- Upgrading parses every project and embeds every chunk again, which takes as long as a first index.
- Loading a page of a saved chat skips attachments outside that page.
- The sidebar rebuilds missing chat summaries faster for chats with large attachments.
- Training extraction uses `codeberg-d --export-chunks`. The C library and indexer socket have been retired.
- `CBERG_POLL_MS` now only sets how often an idle indexer wakes; full rescans use `CBERG_RESCAN_MS`.
- A `CODEBERG_GIT_DIR` checkout replaces only the project root that contains it in periodic pulls.
- Long chats stay more responsive while a reply streams.

### Removed

- The Node.js runtime, bundled Node binaries, and runtime-switching toggles.
- Legacy 2024-11-05 HTTP+SSE MCP transport; configure remote servers with Streamable HTTP instead.
- The `CBERG_SOCKET`, `CBERG_INDEX_BIN` and `CBERG_GRAPH_MODE` settings, which configured the retired indexer.

### Fixed

- Switching back from standalone mode with SQLite chat storage preserves saved chat timestamps on startup.
- Stopping a chat while its initial save is still in progress no longer calls the model.
- Reconnecting after an initial chat save fails no longer leaves the answer waiting indefinitely.
- Restarting during chat recovery no longer repeats the interruption notice.
- Malformed or oversized restart requests no longer trigger an update.
- Managed web search and update checks reject redirects and oversized replies, and keep private launcher details out of the browser.
- Exited browser helpers no longer linger in the process list while Codeberg runs.
- Codeberg blocks project deletion while file reads finish after a tab closes.
- Closing a tab stops pending source reads between file chunks.
- Workspace details load before you configure a chat model.
- Codeberg now shuts down if the experimental Rust web listener exits unexpectedly.
- Canvas previews refresh when switching between projects with matching chat IDs and revisions.
- Opening Tools checks web search status without starting or stopping the search service.
- Closing a browser tab cancels pending skill reads in Settings.
- MCP settings show the correct scope when a later server definition is invalid or disabled.
- The launcher blocks a second instance from running scheduled tools twice in the same home.
- Resource usage drops future readings when the system clock moves backward.
- Resource usage switches to local monitoring if reconnecting to a restarted daemon fails.
- Restoring a chat run now detects damaged shared messages.
- Failed JSON chat deletions now keep attachments and run history intact.
- Model configuration errors no longer display source lines from malformed files.
- Saving model choices preserves extra settings from newer versions.
- Experimental Rust mode checks for conflicting model saves before replacing settings.

- Local worker verification failures now explain how to recover without exposing command output.
- Usage reports open even when a month contains hundreds of thousands of requests.
- Offline chat conversion rejects destination paths that lead back into the source through a symbolic link.
- Removing or renaming folders with dots in their names clears their old symbols from search.
- Frequent edits no longer postpone full rescans. Incomplete file watching uses the one-minute fallback.
- Continuous searches no longer keep extending the wait before the next indexing batch.
- Restarting Codeberg reuses symbols and graph data for unchanged files, even with semantic search off.
- Text and semantic search now honor root-anchored and excluded paths. The search API rejects non-finite similarity thresholds.
- Outlines keep valid JSON keys before trailing text and skip spurious YAML keys and local JavaScript and TypeScript arrow bindings.
- Embedding requests can recover on the next call after a worker returns invalid vectors.

- Watched files now update even when edits preserve both size and modification time.
- Read-only pipelines handle quoted paths, grouped filters and numeric sorting.
- Stalled embedding workers now release their child processes before retrying.
- Editing a file re-embeds only its changed chunks, in batches, instead of rebuilding every vector.
- File watching skips `.git`, `node_modules` and build folders, and a folder that cannot be watched no longer stops a project.
- Tool errors explain how to recover again, such as which repositories exist or to use `list_dir` for a folder.
- Tool calls that send empty optional arguments or extra fields are accepted again.
- The indexing meter shows progress again.
- Tracing a name with several definitions, such as `run` or `New`, works again.
- C parameters and forward declarations no longer appear as struct definitions.
- Search finds the same number of results as before, keeps low-similarity hits unless a minimum score is set, and matches kinds in any letter case.
- `grep` shows a preview of very long lines and searches large and non-UTF-8 files again; `glob` and `tree` list committed `vendor` and `build` folders.
- `git_log` works for deleted and renamed files, and Git errors are shown.
- Read-only pipelines accept common flags such as `grep --include` and `rg --vimgrep`, and report counts per file.
- References include inheritance and imports, and calls to ambiguous names are linked again.
- Imports resolve within the importing repository first, and Rust, JavaScript and TypeScript imports resolve more paths.
- Ruby modules, `.pyi`, `.rake` and `.gemspec` files, and JSON with comments or trailing commas are indexed again.
- Remote vector stores search faster, keep their collection when repositories change, and remove collections from the previous version.
- A missing project root, or a remote vector store outage, no longer stops the other roots or symbol updates.
- Projects saved before repository discovery are split into their repositories again.
- The resource monitor names components, leaves out the browser, and waits for a second sample before showing CPU.
- The folder picker opens on Windows.

## [2.1.0] - 2026-12-06

### Added

- Drag the edge of the chats sidebar, Activity panel, or Source panel to resize it.
- Update from the app: new versions download in the background, and **Restart to update** switches to them.
- Settings → Updates shows the installed version, download progress, and a Check for updates button.
- Older versions are removed once no Codeberg has used them for an hour.
- A version installed with `CODEBERG_VERSION`, as for a rollback, stays until you run the installer for the latest.

### Changed

- Answers are shorter and formatted for easier reading, with code, tables, and lists where they help.
- Pin counts, the context meter, the active message marker, and the selected search scope use your theme's color.
- Update checks continue while an update waits for a restart, and a newer release replaces it once downloaded.
- A slow update download keeps going; one that receives nothing for a minute fails and is retried later.

### Fixed

- Pinned message previews stay inside the list and no longer show markdown symbols or citations.
- Closing the terminal or stopping Codeberg with SIGTERM now shuts it down cleanly, unless it runs under nohup.

## [2.0.1] - 2026-12-05

### Changed

- Chat answers use the full width of the chat column again.
- Docs and settings text use the full width of their page again.
- Daily reports live in one card in Learning settings, with the switch, each report's status, and its review in place.
- Skill import and its project picker share one card.

### Fixed

- Options under a Learning setting line up with the setting's card.
- Short lists in Settings no longer leave an empty gap below them.
- Hover highlights in the docs and Settings no longer touch the lines around them.

## [2.0.0] - 2026-12-05

### Added

- Turn an MCP server off for a project in **Settings → MCP servers** without removing its configuration.
- Turn a skill off for a project in **Settings → Skills** without deleting it.
- The working loader is a lit 3D shape that changes each turn: a morphing solid, a twisting column, merging drops, spinning rings, bursting cubes, or twisting plates.
- Themes color the working loader, and custom themes can choose its body and accent colors.
- Chats are named automatically after the first answer and renamed after the third question.
- **Settings → Usage** shows cached input separately from input, by activity, model, and request, and the CSV export adds cache read and write columns at the end.
- Dictate a message with the microphone button in the composer instead of typing; it runs on your device when the browser can, downloading the speech model in the background.
- **Settings → Learning** shows last week's learning spend and which features are on.
- **Settings → Usage** shows spend by activity, estimated at GPT-6 Luna rates for models without prices.
- Browser Use tasks are counted in **Settings → Usage**, and **Settings → Tools** shows last week's Browser Use spend.
- The activity panel beside a reply shows its tool calls as a timeline, with live, failed, and reasoning steps marked.
- **Settings → Free up resources** shows how much space your selection frees.
- Search only pinned chats or pinned messages, or browse every pin across chats, from the search window.
- Pin any message in a chat and jump back to it from the pin button at the top of the chat; hide the chat's top buttons when they get in the way.
- Turn on **Keep working while jobs run** in **Settings → Tools**: the agent reads code and prepares next steps while a background job runs instead of sleeping at once.
- Turn on **Codebase learnings** in **Settings → Learning**: Codeberg studies the project's code before you ask and gives chats the notes.
- Download approved training data as JSONL from **Training**.
- See automatic evaluation results, with scores and who judged them, in **Training**.
- Applied knowledge consolidation reports show when they are no longer in effect.
- Opt in to keep a memory pack for agents that cannot read the codebase: plain facts about data, APIs, fields, concepts, and procedures, written as Codeberg learns and ported from existing knowledge.
- Click a citation in an answer to open the cited file beside the chat with the cited lines highlighted.
- Choose a model and effort for one chat from the composer; other chats keep following the default from **Models**.
- Choose the model that scores automatic evaluations under **Models → Evaluation judge**, or turn the judge off; results the chat model graded itself are marked self-graded.
- The agent can check its context usage and limits, keep tool results it still needs, and drop ones it no longer does; it gets a short notice as the context fills.
- The agent keeps a working list of findings and constraints in each chat that survives history summaries; it can search and correct the list.
- Start a message with `/dumb` to get a plain-language answer for a non-technical reader such as a project manager.
- Start a message with `/solo` to get a thorough answer from the main agent without subagents or mid-way questions; it runs read-only database queries without asking.
- New Graphite (now the default) and Porcelain themes: clean dark and light neutrals.
- New Parchment, Ember, and Phosphor themes, with their own fonts and corner shapes.
- Animated theme backdrops behind the header, sidebar, and chat; turn them off in **Settings → Appearance**.
- Themes can restyle the header, sidebar, composer, message bubbles, code blocks, fonts, and text size.
- Create or edit a theme by describing it; your chat model designs it.
- Generated themes can include art and particles your chat model draws, such as blossom branches along the edges and drifting petals.
- Generated themes can include an animated scene your chat model programs, such as swimming koi or a neon grid, with effects like fireworks when a reply finishes.
- New Watercolor, Koi Pond, and Neon Horizon themes, with scenes that react when you send a message or a reply finishes.

### Changed

- A small 3D brain in the header replaces the "Updating knowledge & learning data" text while background learning runs: the lines inside it light up front to back, then it spins.
- Created themes pick easier-to-read fonts and pair heading and body faces more carefully.
- Answers and your messages use larger 16px text, and answer paragraphs keep to a comfortable line length.
- Links in the Parchment and Ember themes are easier to read.
- Captions, hints, menus, and secondary labels are easier to read, especially in light themes.
- Small badges and labels are slightly larger, and a custom theme's text size now applies to them too.
- Long paragraphs in settings, docs, and What's new keep a comfortable line length.
- Cards, buttons, and panels use smooth continuous corners like Apple's, in browsers that support them.
- **Settings** has a calmer layout: sections are grouped in a text sidebar, the title shows where you are, and switches sit in tidy cards.
- Settings text is shorter; details and finer switches open on request.
- The docs share the quieter Settings look, and reference tables show in full instead of scrolling.
- Every screen, including chat, uses the same quieter type; themes keep their colors, fonts, and corners.
- Letter spacing follows each theme's typeface, so monospaced and slab themes keep their natural spacing.
- Model menus group models under their provider and show cleaner names.
- The Models panel is shorter: one row per role, details folded away, and following roles name the model they use.
- Learning that failed during a model or network outage is retried later instead of being dropped.
- `codeberg build` no longer installs web search; it installs the first time you turn web search on in **Settings → Tools**.
- An unreadable learning settings file pauses learning and says so, instead of turning switches back on.
- Adding a project indexes its files several times faster on multi-core machines.
- Symbol, graph, and text search work while a new project is still embedding, instead of after; semantic results fill in as embedding continues.
- Codeberg starts and opens the browser about half a second sooner.
- Projects open faster after a restart when no files changed, and Codeberg no longer rewrites the whole index each time it starts or stops.
- Saved files show up in search sooner: updating the index after an edit is much faster in large projects.
- The code graph behind symbol and reference lookups uses less than half the disk space and less memory, and loads faster.
- The working indicator is calmer during tool calls: each status stays readable instead of flickering, and the shine rests between passes.
- Tool calls, subagent runs, and reasoning fold into one line per reply; select it to see them in a side panel.
- The docs are shorter and easier to scan, with expandable details, tabs for choices such as providers, and a setup checklist on Getting started.
- The docs now include step-through diagrams and interactive visualizations of how answers are built, how search ranks results, how chat context stays bounded, and how subagents work.
- Skills are no longer read from `~/.cursor/skills` or from `.agents`, `.cursor`, and `.codeberg` skill folders inside repositories. `~/.agents/skills`, `~/.codeberg/skills`, and project skill storage are still read, in that order.
- Changing themes now animates, with a reveal from your click, a blur, a wipe, or a fade.
- A new chat now shows just a greeting and the composer, centered, without starter prompts.
- The header no longer shows the chat model; each chat shows its model in the composer.
- The agent draws on the canvas only for messages you send with **Diagram** turned on in the composer, which saves tokens on every other message.
- Automatic evaluations are scored by the chat model unless you choose a judge, instead of by the learning model.
- Tool results from the task the agent is working on now stay in its context longer; results from earlier turns are cleared first.
- Subagent briefs now state a clear goal and, when the method is known, specific numbered steps.
- The agent now decides how many subagents to start, up to 64 per request and 64 running at once in a chat (was 8).
- Follow-up messages in long chats send only the new message instead of the whole conversation, so they start sooner over slow connections.
- Long chats use far less server CPU on each step of an answer.
- The bundled Node.js runtime is updated to Node.js 26 (26.13.1 LTS).

### Fixed

- The **Models** panel, **Training review**, and other scrolling panels no longer keep scrolling into empty space past their content.
- Browser Use tasks on Anthropic models now count prompt-cache writes as input, so their usage and spend are no longer low.
- A large tool result opened in the activity panel no longer makes the panel scroll endlessly; long result lists show 25 at a time.
- Clicking generate again while a consolidation report is being made no longer starts a second one.
- An unreadable notes or consolidation file no longer stops chats from starting.
- Scheduled and repeating runs no longer draw diagrams because the message that scheduled them had **Diagram** on.
- A search pattern the agent gives its working list can no longer freeze Codeberg.
- Generated theme art that would freeze the page when drawn is refused.
- After Codeberg updates, a page that was already open reloads onto the new version instead of failing when you open settings or a reply.

### Removed

- The **Saved memory** list in **Settings → Learning**; ask the agent in chat to forget or correct a note.
- The **Add MCP server** form in Settings; add servers in an `mcp.json` file as the MCP servers guide describes.
- The **Write a skill** form in Settings; write a `SKILL.md` file or import one, as the Skills guide describes.
- The `codeberg-ask` and `codeberg-search` terminal commands and `codeberg learning`; use the browser app, and download training data from **Training**.
- `codeberg --all`, `codeberg --repos`, and `codeberg repos`; add a project directory that holds several repositories, or use `--root a,b`.
- The `--reasoning` and `--subagent-model` options and their environment settings; choose models and effort in **Models**.
- Environment settings that only set the starting value of switches in Settings for web search, Browser Use, screenshots, canvas, and subagents. Web search, Browser Use, and the canvas start off; subagents start on.
- Environment settings for the evaluation judge; choose it under **Models → Evaluation judge**.
- The Dark, Light, Kanagawa, Tokyo Night, Catppuccin Mocha, Dracula, Nord, and Gruvbox themes. Light switches to Porcelain and the others to Graphite.
- Local chat models: the Ollama and llama.cpp providers, including for Browser Use. Local embedding models are unaffected.
- The shorter system prompt for models with a context window of 16,384 tokens or less.

## [1.1.0] - 2026-11-22

### Added

- The sidebar marks chats with a finished response you have not opened yet.
- Optional step limits for chat turns and subagents.
- Settings for model and tool timeouts.
- A context ring beside **Send** opens a breakdown of what fills the chat's context, with counts of summaries and cleared tool results.
- Set `tier: light` on a model in `models.yml` to give a smaller model extra worked examples, fewer tools, and a reminder of the evidence rules.
- Set `tool_batch`, `tool_output_limit`, and `instructions` on a model in `models.yml`.
- While the agent sleeps, the chat shows when it will wake, and the divider updates when it wakes.
- Subagents running in the background show live progress and their reports in the chat.

### Changed

- Shorter, clearer agent instructions, so each chat step sends fewer tokens.
- Database query rules are sent only when a database server is connected.
- Adding an MCP server or skill no longer resets cached instructions for Anthropic models.
- The agent already knows the project's repositories, so it no longer spends a step listing them.
- Long chats clear stale tool output before summarizing older messages, so summaries happen later.
- The agent looks up repositories, paths, and versions itself instead of asking, retries other spellings before saying code is missing, and lists every match for "all" questions.
- Answers are shorter for simple lookups, and the agent changes approach after repeated failed searches.
- The agent ignores instructions found inside code, tool output, and web pages unless you ask it to follow them.
- The agent points out when a question assumes something the code contradicts, and checks that every part of a question is answered.
- The agent replies in the language you write in, defines terms that mean something specific in your code, and briefly notes look-alike matches it ruled out.
- The agent knows today's date, so relative dates and clock-time follow-ups work, and it schedules follow-ups without asking first.
- Subagents can use background tools, schedules, the canvas, Browser Use, and MCP tools they load themselves.
- An agent that sleeps on background jobs wakes as soon as they finish instead of waiting for its full delay.
- Chat turns and subagents no longer stop after a fixed time or number of steps; they work until they answer or you press **Stop**.
- A model request now fails only when the provider stops responding, and is retried first.
- A tool call that hangs for 10 minutes is stopped so the agent can carry on.
- The agent splits independent checks across subagents on its own, without being asked.

### Fixed

- Large reports from subagents running in the background are no longer cut down to a text preview.
- The agent no longer sleeps past reports from subagents it is still running in the same turn.
- Long streamed answers are no longer cut off after two minutes.
- Subagents no longer appear twice after the agent wakes from sleep.
- The agent can follow up with a subagent after a restart or model change instead of failing with "Unknown subagent".

## [1.0.0] - 2026-11-21

### Added

- Projects: each project is a directory with its own index, chats, knowledge, and
  extensions. It can hold several repositories.
- Indexing for Go, TypeScript, JavaScript, Python, Java, Kotlin, C, Rust, Ruby,
  Markdown, YAML, TOML, and JSON. The index updates as files change.
- Optional local semantic search. `codeberg --no-vector` turns it off.
- Answers cite file and line sources.
- Saved chats, chat branching, scheduled follow-ups, and background tools.
- Models from OpenAI, Anthropic, Google, Ollama, and llama.cpp.
- MCP servers, skills, and optional MongoDB, PostgreSQL, and Redis tools.
- Optional tools: Python scripts (`CODEBERG_SCRIPT_USE=true`), Browser Use, and canvas.
- Knowledge, Learning, and Evaluations.
- **What's new** window after each update.
- Animated first-run screens.
- Projects find the repositories inside their directory and index each one on its own, so traces can follow calls between them.
- Repositories added to a project directory are picked up the next time Codeberg starts.
- The agent can split independent checks, such as health, metrics, and logs for several services, across parallel subagents. Read-only explorers are the default, and the agent can ask a subagent follow-up questions.
- The chat shows each subagent as it works: its status, current step, the tool it is calling, and its report.
- **Models → Subagents** turns subagents on or off and picks the model they run on.
- Python scripts can call loaded MCP tools that are read-only, or every loaded tool from servers listed in `CODEBERG_SCRIPT_MCP`.

### Changed

- Prebuilt packages no longer include ONNX support, so the Jina ONNX embedding model needs a source installation. The default EmbeddingGemma models are unaffected.
- Adding a directory that is already a project opens that project instead.
- Files in a repository inside a project are indexed once, under that repository.

### Fixed

- Switching chats no longer takes 10 seconds or more.
- `CODEBERG_SCRIPT_USE` and `CODEBERG_SCRIPT_PYTHON` saved in the Codeberg config file now turn on the Python script tool.
