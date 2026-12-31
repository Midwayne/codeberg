## Built-in tools

| Tools | Use |
| --- | --- |
| `search_code`, `hybrid_search` | Find relevant source (with embeddings). |
| `grep`, `glob` | Match exact text or paths. |
| `find_symbol`, chunk tools | Find declarations and indexed pieces. Exact names come first, then names starting with the query. |
| `search_graph`, `trace_path`, `find_references` | Callers, callees, and usages; no embeddings needed. |
| `read_file`, `head`, `tail`, `sed` | Read files or ranges. Read-only sed scripts support address blocks and substitutions. |
| `pipe` | Chain text tools, for example `rg -l TODO` followed by `sort -u`. Only the first stage accepts file paths. Output is limited to 256 KiB per stage and the pipeline has 15 seconds. |
| `list_dir`, `tree` | Browse the tree. |
| `git_log`, `git_blame` | Git history. |
| `context_*`, knowledge tools | Reuse evidence and [saved findings](/docs/knowledge). |
| `worklist_*` | The chat's [working list](#keep-a-working-list). |

For `grep`, `hybrid_search`, and `find_references`, omit `repo` to search the whole project. Selecting a repository includes its nested repositories. Use the returned repository key and relative path together to open a match.

Source tools are read-only and limited to your project. [MCP servers](/docs/mcps) can add tools that write to outside services; [skills](/docs/skills) add instructions, not tools.

## Choose a graph tool

| Question | Tool |
| --- | --- |
| Where do I start in this codebase? | `get_architecture`: size, languages, hub symbols, entrypoints |
| Which `Save` is this? | `search_graph`: exact name with repo, kind, path, lines |
| Who calls it, or what does it call? | `trace_path`: `direction: "in"` or `"out"`, `max_depth: 1` for direct links (at most 16) |
| Where else is it used? | `find_references`: graph links plus text matches |
| What might my change affect? | `detect_changes`: changed symbols and their nearby callers |

```text
Find Save in storage/src/store.ts and show its direct callers.
Check the source lines before explaining what each caller does.
```

Graph confidence is a heuristic. Same-name methods may stay ambiguous and dynamic calls may be missing, so an empty result does not prove absence. Service and RPC links need manual tracing. See [Language limits](/docs/indexing#follow-dependencies-across-repositories).

::: details Graph tool details
- `search_graph` is exact and case-sensitive; use `grep` to discover names.
- Pass a result's `repo` and path as `trace_path`'s `path_prefix`. Filters pick the starting definition only; later hops can cross into other repositories through imports.
- Use a file node with `edge_kind: "imports"` for file dependencies, or a type with `"contains"` for its members.
- `detect_changes` reads the selected Git repository; "direct" and "transitive" mean graph distance, not confirmed breakage.
:::

## Inspect symbol usage

`find_references` combines graph links with whole-word text matches, so it finds uses the graph missed. Text matches at a graph hit are not repeated.

| Option | Meaning |
| --- | --- |
| `symbol` | Exact spelling. |
| `repo` | Repository of the target; omit to search all. |
| `path_prefix` / `path_glob` | Narrow the graph target / the text matches. |
| `limit` | Shared budget, default 50, max 200; graph links first. |

The result is always `partial`. `limit_reached` means evidence was cut; narrow and repeat. `graph_error` or `lexical_error` mark a failed source while keeping the other. See [Graph coverage](/docs/indexing#follow-callers-and-references).

## Schedule a follow-up

In a browser chat, ask the agent to come back later:

```text
In 10 minutes, check this project again and summarize what changed.
```

For repeats, give a start and interval: "Starting in one hour, check every hour." Clock times like "tomorrow at 9" work. The agent schedules without asking and tells you when it will run.

### View and cancel schedules

- **Settings → Scheduled runs** lists every chat's schedules in the project. **Active** shows pending work, **All** includes history.
- **Cancel schedule** stops future runs; **Stop & cancel** also stops a running one. **Open chat** jumps to the conversation.
- In a chat, the **Scheduled** header button (shown only when that chat has schedules) opens its own list. A clock beside a sidebar title marks pending work.

You can also ask: "List this chat's scheduled runs" or "Cancel schedule <id>".

::: details Timing, costs, and recovery
- Each run uses the same project, chat, and model as the turn that created it, and normal provider and MCP costs.
- Keep Codeberg running and the computer awake; closing the browser is fine. Schedules survive restarts.
- Overdue schedules run once; missed repeats are skipped. Repeats are at least 60 seconds apart; no cron rules or daylight-saving adjustment.
- A failed or stopped run ends its schedule. Deleting a chat cancels its pending work. Archiving does not.
- Open chats pick up scheduled replies within five seconds; drafts are untouched.
- Each chat keeps its latest 100 schedules, with up to 100 active.
- Terminal questions do not run a scheduler.
:::

::: details Scheduling tools
| Tool | Inputs |
| --- | --- |
| `schedule_run` | `prompt` and one of `delay_seconds`, `run_at` (ISO time with zone), or `after_tool_call_id`. Add `every_seconds` (≥ 60) to repeat. |
| `list_scheduled_runs` | This chat's schedules. |
| `cancel_scheduled_run` | Cancel by `id`; a run already started continues. |

`after_tool_call_id` adds a follow-up after that call finishes and the turn ends. After a crash, a call with no recorded outcome makes its follow-up fail instead of repeating the call.
:::

## Let a long tool work while the agent sleeps

For work that takes minutes or hours, the agent can start it, end its turn, and choose when to check:

```text
Start this scan once. Check in two minutes; if it is still running,
choose when to check again. Keep checking until it completes, then summarize.
```

::: loop 2 Work that outlasts a turn
- Start — `start_background_tool` launches the job and returns a job ID at once.
- Sleep — `sleep_agent` ends the turn with a continuation prompt and a wake-up time. No model runs while it waits, unless [proactive compute](#keep-working-while-a-job-runs) is on.
- Wake and check — A new turn in the same chat reads `background_tool_status`. Still running? The agent picks a new delay and sleeps again.
- Answer — Once the job finishes, the agent reads the result and writes the summary.
:::

The chat shows a **Sleeping · wakes in 10m** divider that counts down, then **Woke up**. Each wake-up resumes in the same chat under a **Resuming scheduled task…** divider; select it to read the prompt. No model runs while the agent sleeps.

| Tool | Does |
| --- | --- |
| `start_background_tool` | Runs a tool detached and returns a job ID. |
| `background_tool_status` | Status, progress, and result of a job (or all of this chat's jobs). |
| `sleep_agent` | Ends the turn with a continuation `prompt` and `delay_seconds` or `run_at`; optional `job_ids` (up to 8) wake it early when they finish. |
| `cancel_background_tool` | Asks a job to stop. |

::: details Limits and restarts
- Eight live jobs per chat, 32 per project, 32 MiB per record.
- Jobs have no turn deadline, though the tool or service may time out. Approval-required and agent-control tools cannot run detached.
- After a restart, unfinished jobs become **Interrupted** and are never rerun. Check outside state before retrying.
- Cancelling a wake-up leaves its job running, and vice versa.
- If an MCP returns its own job handle (for example Kafka's `scan_messages` with `wait_seconds: 0`), the agent saves it, sleeps, then calls the server's `get_job`. Use the server's `cancel_job` to stop it. Those jobs live only as long as the MCP process.
:::

## Keep working while a job runs

Proactive compute is off by default. When it is on, an agent that asks to sleep on a running job keeps working first: it rereads code, plans the next step, and works out what it will do if the job succeeds or fails. That work stays in the chat, so the turn after the job finishes starts further ahead.

1. Open **Settings → Tools** and turn on **Keep working while jobs run**. It applies to all projects from the next chat turn.
2. Optionally change the budget per wait with `CODEBERG_PROACTIVE_TOKENS` (default `4096`) and restart Codeberg.

Until the agent has generated that many tokens since it first asked to sleep, `sleep_agent` answers **Not sleeping yet** with a nudge and the turn continues. Then it sleeps as usual and wakes when the jobs finish. If the jobs already finished, it is told to read their results instead.

::: details Costs and limits
- It trades tokens for time: the agent finishes sooner but spends up to the budget again on each wait.
- Only the main agent's sleeps on background jobs count; a sleep with only a delay, and subagents, are unchanged.
- The agent may sleep after three declined sleeps in one wait, even with budget left.
- Normal tool permissions apply, so an action that needs approval still waits for you.
- Budgets count output tokens your provider reports; reasoning tokens count when the provider includes them.
:::

## Keep a working list

Long chats get summarized, and summaries can lose detail. The agent keeps a working list of what it must not lose: confirmed findings with citations, your constraints, decisions, and plan steps. It rereads the list after summaries and before long answers.

```text
Add to your working list that releases must not change codeberg.h.
Show your working list.
```

The list is notes, not evidence; the agent rechecks code before citing it. To keep something across chats, use [Knowledge](/docs/knowledge).

::: details Working list tools and limits
| Tool | Does |
| --- | --- |
| `worklist_add` | Up to 20 entries per call, under 2,000 characters each, optional `tags`; duplicates skipped. |
| `worklist_read` | Entries in order; filter by `pattern` (`regex: true` for regex) or `tag`. |
| `worklist_retire` | Marks an entry wrong, with an optional `reason` and `correction`. |

One list per chat, shared by its subagents and kept across restarts; deleted with the chat. Branches start empty. Up to 500 entries. Terminal questions keep it in memory. No model calls.
:::

## Split work across subagents

When a request needs several independent checks, the agent hands each to a subagent with `run_subagents`. They run at once on a smaller model and return short reports; the agent checks them and writes the answer.

```text
Check the health, error-rate metrics, and last hour of logs for checkout,
billing, and search in staging. Summarize anything unusual.
```

::: diagram subagents
Each subagent starts from its own brief, runs at the same time as the others, and returns a short report.
:::

### Watch subagents work

Select the reply's activity line to open the **Activity** panel, where each call shows as a card with a row per subagent: **Queued**, **Running**, **Done**, **Stopped at its step limit**, or **Failed**. Running rows show the current step and tool. Select a row for its report, brief, tokens, and transcript path.

::: details How subagents behave
| | |
| --- | --- |
| Model | **Models → Subagents**; default uses the summary model, then the chat model. |
| Types | `explorer` (default) only investigates. `worker` may also change things when asked. |
| Tools | Both use every MCP tool. Workers can also run scripts, start background tools and schedules, edit the canvas, and use Browser Use. |
| Not available | Sleeping, memory changes, more subagents, approval-required tools. |
| Limits | Up to 64 per call and 64 at once per chat. No time or step limit unless `CODEBERG_SUBAGENT_MAX_STEPS` is set. See [timeouts](/docs/environment#context-and-tool-calling). |
| Context | Only its brief, not the chat. |
| Follow-ups | `message_subagent` continues a subagent from its history, restoring it from its transcript if needed. |
| Failures | Reported with the error; others still return. **Stop** cancels all. |
| Transcripts | `subagents/<agent_id>.json` in the project's context folder. |

Each subagent makes its own requests: eight tasks cost about eight small investigations and can hit rate limits. Quick lookups and dependent steps stay with the chat model.
:::

### Sleep while subagents work

For a long sweep, the agent can run `run_subagents` as a [background tool](#let-a-long-tool-work-while-the-agent-sleeps) and sleep on its job ID, waking when they finish. The reply's activity line shows **In background** until they finish, and the card in the **Activity** panel keeps updating.

### Turn subagents on or off

Use the **Subagents** switch in **Models**, or start a message with `/solo`. Changes apply to the next message.

## Follow the evidence

Ask for a concrete investigation, then check what came back:

```text
Trace this endpoint to the storage layer. Check callers and cite each step.
```

Hover a citation for its path and lines; click it to open the cited file beside the chat with those lines highlighted. If a preview times out, open the citation again to retry. Closing the tab stops a pending read after the current file operation returns.

Search can miss things and models can misread results, so narrow broad answers with a file, function, or error string. While files are being scanned, index-only tools report `NOT_READY`, which does not mean a symbol is absent. While chunks embed, semantic search can miss results that symbol and text search find.

## Large tool results

Results over 12,000 characters are saved locally; the agent gets a preview and path (change with `tool_output_limit` in `models.yml`).

::: details Reading saved results
| Tool | Per call |
| --- | --- |
| `context_read`, `context_tail` | 400 lines |
| `context_grep` | 40 matches by default, up to 100 |
| Any context file | Up to 50 MiB |

Pages aim for 8,000 characters; long lines come in 2,000-character pieces with continuation positions (`start_line`, `start_column`, 1-based UTF-16). `context_grep` is plain text by default; `literal: false` makes it a JavaScript regex (patterns up to 16,384 code units, 32 nested groups, two seconds total). On timeout it returns what it found. For multi-line text, grep one line and open the surroundings with `context_read`.
:::

## Optional decisions tool

**Models → Decisions API** adds `decide`, which hands bounded judgments (which file to read, relevance, next step) to a cheaper model. It can read candidate files itself, so source never fills the chat context. It cannot find candidates, write prose, or act. Setup and limits: [Use a decisions API](/docs/models#use-a-decisions-api).

## Optional web tools

**Web search is off by default.** Turn on **Settings → Tools → Web search** for all projects; it applies to new turns.

| Setup | Needs |
| --- | --- |
| Managed SearXNG | Git, Python 3 with venv/pip, network; first setup takes minutes |
| Your own SearXNG | `CODEBERG_SEARXNG_URL`, with JSON responses allowed |

Codeberg restores your search setting at startup. Opening Tools only checks the current search status. URL fetching works without search.

Tools reports an error if the managed service redirects a request, sends an invalid reply or exceeds the 64 KiB reply limit. Restart Codeberg and retry. If search still fails, toggle it off and on and read `logs/searxng.log`.

> **Master switch:** `CODEBERG_WEB_USE=false` turns off search, URL fetching, and Browser Use until you change it and restart.

## Browser Use delegation

**Settings → Tools → Browser Use** lets the agent hand a website task to a local browser agent. Off by default; needs uv, Chrome or Chromium, and a vision model. See [Browser Use](/docs/browser-use).

## Optional canvas

Turn on **Settings → Canvas**, then select **Diagram** (beside the attach button) for each message that should draw. The agent draws alongside its answer and the chat shows a **Canvas** card; **Open canvas** opens it in a new tab, where agent edits appear within a second.

A canvas belongs to one chat in one project. Switching projects loads that project’s drawing even if the chat names match.

Without **Diagram**, the agent cannot see or change the canvas, and the message costs fewer tokens. It never draws unasked.

::: details Shape styles the agent uses
| Role | Look |
| --- | --- |
| Service / Component | Blue / violet rounded box |
| Data store | Green ellipse |
| Queue | Teal box |
| External system | Grey dashed box |
| Actor | Orange ellipse |
| Decision | Amber diamond |
| Step / Error / Note | Neutral box / red box / yellow sticky |
| Title / Boundary | Heading / dashed grey group area |

Boxes fit their labels, groups resize around members, and dashed arrows mean async or optional links. Layout follows the arrows and avoids crossings; the agent fixes overlaps before replying. Your own moves and colors are kept.
:::

::: details Excalidraw features you can ask for
Styles (sketchy, clean, rough; several fonts; sharp or round corners; grid), straight, curved, or elbow arrows, many arrowheads including crow's-foot, named frames, fills and opacity, freehand shapes, small SVG icons, groups, and locked elements. For example: "redraw it in a clean style with elbow arrows". Links and embedded pages stay off. Connected arrows are rerouted on each agent edit.
:::

## Optional script playground

`run_script` lets the agent write a short Python script that chains tool calls, for work where each call depends on the last:

```sh
codeberg config set CODEBERG_SCRIPT_USE=true   # then restart
```

```text
Grep for every handler registered in backend/src/api/mod.rs, read each one,
and list the handlers that do not check the request method.
```

Needs Python 3 on `PATH` (or `CODEBERG_SCRIPT_PYTHON`). Only printed output reaches the agent, so scripts can process many results and return a summary. The chat shows the script, output, exit code, and call count.

> **Not a sandbox.** Scripts run as your user with normal file and network access. Codeberg starts each in an empty temporary folder and passes no secrets, but cannot stop a script from touching other files. Enable it only for models and projects you trust.

::: details Script API and limits
| API | Does |
| --- | --- |
| `tools.grep(pattern="x")`, `call("grep", ...)` | Run one tool, get its result as Python data. |
| `parallel([...])` | Run independent calls at once; `return_errors=True` keeps failures in place. |
| `ToolError` | Raised for failed, unavailable, or disallowed calls. |
| `TOOL_NAMES` | Tools the script can call. |

No limit on run time, calls, or output; at most 16 calls run at once. **Stop** kills the script and its processes. Long scripts can run as background tools. Scripts can call read-only source, search, context, knowledge, and web tools, and `decide`; not Browser Use, canvas, scheduling, or background tools. Calls inside a script add no citations; the agent cites what it prints.
:::

::: details MCP tools in scripts
A script can call an MCP tool once the agent has loaded it with `load_mcp_tools`, and when the server marks it read-only or you trust the server:

```sh
codeberg config set CODEBERG_SCRIPT_MCP=jira,databases
```

The read-only mark is the server's own claim. Results arrive as Python data (`content`, plus `structuredContent`). Every MCP call from a script is saved in the run record. A loop can call a tool many times, so trust only servers whose tools are safe to repeat.
:::

::: details Save script output to a file
With `output_to_file: true`, everything the script prints goes to a file in the project's `context/scripts/`. The agent gets `output_file`, `output_bytes`, and an `output_preview` (first 1,000 and last 2,000 characters), and can search it with `context_grep` or read it in a later script. Files are kept until you delete them.
:::

## Experimental search composition

```sh
CODEBERG_SEARCH_BUNDLE_USE=true codeberg
```

`search_bundle` combines up to four repository/query pairs, hybrid results, symbols, and up to eight chunks in one read-only call, capped at 10,000 characters. Needs embeddings. Off by default while quality and cost are evaluated.
