Codeberg uses hosted models in five roles. Set them under **Models** in the header.
Saving a choice keeps extra fields from newer versions. Resetting an optional choice to its default clears that selection and its extra fields.


| Role | Does | Default |
| --- | --- | --- |
| Chat | Answers and picks tools. [Override per chat](/docs/chats#choose-a-model-for-one-chat). | `CODEBERG_MODEL` |
| Learning | Background knowledge work and evaluations. | Chat model |
| Summaries | Condenses older chat history. | Chat model |
| Subagents | [Parallel checks](/docs/tools#split-work-across-subagents) for the chat agent. | On, summary model |
| Embedding | Local semantic search. See [Indexing](/docs/indexing). | EmbeddingGemma 2 |

## Choose a provider

Set `CODEBERG_MODEL` to `provider:model` and add the matching key. Local chat servers such as Ollama and llama.cpp are not supported.

::: tabs
== OpenAI
```sh
codeberg config set CODEBERG_MODEL=openai:your-model-name
```

Key: `OPENAI_API_KEY`
== Anthropic
```sh
codeberg config set CODEBERG_MODEL=anthropic:your-model-name
```

Key: `ANTHROPIC_API_KEY`
== Google
```sh
codeberg config set CODEBERG_MODEL=google:your-model-name
```

Key: `GOOGLE_GENERATIVE_AI_API_KEY`
:::

Run `codeberg config edit`, add the key, and restart. Providers without a key are unavailable. Keys belong in config or the environment, never in `models.yml`.

## Add a model catalog

To offer several models, create `~/.codeberg/models.yml`. Use names and windows your endpoint supports:

```yaml
providers:
  openai:
    models:
      everyday:
        model: gpt-4o
        label: Everyday chat
        context_window: 128000
        efforts: [provider-default]
        inputs: [text, vision]
```

With a valid catalog, `CODEBERG_MODEL` is optional. Catalog edits are read when settings load; key changes need a restart.

::: details All catalog fields
| Field | Rule |
| --- | --- |
| `everyday` | Catalog key; saved as `openai:everyday`. |
| `model` | Provider model name. Omit only if the key is that name. |
| `context_window` | Required, at least 1,024. Match the endpoint's real capacity. |
| `efforts` | Required list: `provider-default`, `none`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max`. `max` needs an OpenAI Responses-compatible provider. |
| `inputs` | Default `[text]`. Add `vision`, `audio`, `video`, or `pdf` only when supported. Attachments are limited to 20 MB per file. |
| `tier` | `standard` (default) or `light`. See [Tune a model](#tune-a-model-for-smaller-budgets). |
| `tool_batch` | `true` offers the `batch` tool to models that return one call at a time. Default `CODEBERG_TOOL_BATCH`, then off. |
| `tool_output_limit` | At least 4,000. Characters before a tool result becomes a preview. Default 12,000. |
| `instructions` | Text file that replaces the built-in agent instructions. Relative to `models.yml`. |

A replacement model must support attachments already in the chat.
:::

> **Browser Use needs declared vision.** Its model must list `inputs: [text, vision]`, even with screenshots off. See [Browser Use](/docs/browser-use).

## Tune a model for smaller budgets

Small models pick the wrong tool more often and drop rules in long chats. Mark them `light` in `models.yml`; Codeberg does not guess.

```yaml
providers:
  anthropic:
    models:
      quick:
        model: claude-haiku-4-5
        context_window: 200000
        efforts: [provider-default]
        tier: light
        tool_output_limit: 6000
```

| Tier | The chat model gets |
| --- | --- |
| `standard` | Full instructions, playbook, examples, every enabled tool. |
| `light` | The same plus extra short-answer examples, a citation reminder after each message, and fewer tools. |

::: details What light hides, and custom instructions
`light` hides `decide`, subagents, schedules, background tools, `search_learning`, `detect_changes`, `get_architecture`, `git_log`, `git_blame`, `head`, `tail`, and `wc`, even when those are switched on. Search, read, graph, context, web, MCP, scripts, canvas, and Browser Use stay.

Set `instructions: prompts/quick.md` to replace the built-in tool guide, strategy, and [database rules](/docs/mcps#database-mcp) for one model. Codeberg still adds sections for spilled output, MCP servers, skills, and `batch`. An empty or unreadable file stops the chat with an error naming it.

These apply to the chat model only. For models without catalog entries, use `CODEBERG_MODEL_TIER` and `CODEBERG_TOOL_BATCH`. File changes apply next turn; environment changes need a restart. Compare on your [Evaluations](/docs/evaluations) set before and after.
:::

## Select models in the app

Open **Models** in the header, choose models and efforts, and save. New turns and background jobs use the change; running work keeps its choice.

**Defaults** holds Chat and Learning, each with its context size. **Helpers** holds Summaries, Subagents, Evaluation judge, and Decisions API. A role that follows another model names the model it resolves to, such as **Same as chat · GPT-6 Luna**. **How it works** under a role opens the details.

| Setting | Notes |
| --- | --- |
| Chat | The default. Chats left on **Default** follow it. |
| Summaries | Starts as **Same as chat**. A smaller one lowers the cost of [long chats](#how-chat-context-stays-bounded). |
| Subagents | On/off, model, effort. Starts as **Same as summary**. A small, fast model keeps checks cheap; the chat model still reviews reports. |
| Evaluation judge | On/off, model, effort. Starts as the chat model. Pick one at least as capable so it does not [grade itself](/docs/evaluations#choose-the-judge). |

Menus group models under their provider. A model shows its provider beside its name only when two providers use the same name.

Without a catalog, every role can choose only `CODEBERG_MODEL`.

## Use a decisions API

An optional `decide` tool lets the agent hand bounded judgments (which file to read, how relevant a result is, which step is next) to a cheaper decisions model. The chat model still finds candidates and writes the answer.

1. Add `decision_models` under a provider in `~/.codeberg/models.yml`, alongside at least one text model.
2. Set that provider's key in config or the environment and restart.
3. Open **Models → Decisions API**, pick a model, and save. **Off** removes the tool.

```yaml
decisions: openai:fast   # optional initial choice; omit for Off
providers:
  openai:
    decision_models:
      fast:
        model: gpt-6-luna
        label: OpenAI decisions
  typesafe:
    decision_models:
      fast:
        model: jev-latest
        label: TypeSafe Jev
  openrouter:
    decision_models:
      clef:
        model: cloudflare/clef
        label: Clef via OpenRouter
```

| Provider | Endpoint | Key |
| --- | --- | --- |
| `openai` | `https://api.openai.com/v1/decisions` | `OPENAI_API_KEY` |
| `typesafe` | `https://api.typesafe.ai/v1/systemone` | `TYPESAFE_API_KEY` |
| `openrouter` | `https://openrouter.ai/api/alpha/decisions` | `OPENROUTER_API_KEY` |

Ask for it in plain words:

```text
Find candidate files for the caching bug. Use decide to score each candidate
against search snippets first, then read the relevant files to verify the cause.
```

::: details Catalog rules and custom endpoints
The key (`openai:fast`) is what you select; `model` is the provider's model ID; `label` is optional. Decision models ignore `context_window` and `efforts`. Only entries with a key appear. Your saved choice, including **Off**, overrides the YAML default; if it becomes unavailable, decisions turn off. CLI agents load the same choice.

For another compatible provider, set `decision_api` (`openai`, `system-one`, or `cloudflare`), `decision_endpoint`, and `decision_api_key_env`:

```yaml
providers:
  cloudflare:
    decision_api: cloudflare
    decision_endpoint: https://api.cloudflare.com/client/v4/accounts/YOUR_ACCOUNT_ID/ai/run/@cf/cloudflare/clef
    decision_api_key_env: CLOUDFLARE_API_TOKEN
    decision_models:
      clef:
        model: clef
```

Custom endpoints use Bearer auth and must not contain credentials, query strings, or fragments. Launcher config recognizes the three keys above and `CLOUDFLARE_API_TOKEN`; export any other key before launch.
:::

::: details Question types and forwarding files
One call carries shared evidence and 1–64 named questions:

| Question | Returns | Example |
| --- | --- | --- |
| `predicate` | Probability 0–1 | Does this snippet invalidate the cache? |
| `choice` | One of 2–64 values | Which file should be read first? |
| `score` | Weighted score over 2–10 rubric levels | How relevant is each candidate? |

The agent can pass `files` (repo, path, optional lines). Codeberg reads those ranges and sends the excerpts straight to the decisions provider, so source bodies never fill the chat context. Without custom questions, it asks one relevance question per file; several files can score high.

```json
{
  "state": "Find files relevant to stale cache entries after a write.",
  "files": [
    { "repo": "app", "path": "src/cache.ts", "start_line": 40, "end_line": 120 },
    { "repo": "app", "path": "src/routes.ts" }
  ]
}
```

| Limit | Value |
| --- | --- |
| Files per call | 1–8; duplicates read once |
| Excerpt per file | 200 lines and 4,000 characters (default: first 200 lines) |
| State with files | 8,000 characters |
| State plus evidence | 48,000 characters |
| Whole request | 128,000 characters |
| Custom question text | 4,000 characters each |

If any file cannot be read, no provider call is made. A truncated excerpt or low score does not prove a file irrelevant. Images, audio, prose generation, and arbitrary JSON are not available.
:::

::: details Costs, caching, and failures
- Decision calls add provider charges; savings depend on the task and are not guaranteed.
- Identical calls within 60 seconds in one run are reused (`cached: true`, up to 32 results); changed files, questions, model, or key make a new call. Failures are not reused.
- For OpenAI, source evidence goes first as a prompt-cache prefix (30-minute TTL, at least 1,024 tokens). Cache writes can add charges. Fast, Flex, Batch, and 12-hour retention are not applied. See the [OpenAI Decisions reference](https://developers.openai.com/api/reference/resources/decisions/methods/create).
- A refused question keeps the other answers; the batch is not replayed.
- Browser calls appear under **Decisions** in Usage; CLI calls are not recorded.
- A 15-second timeout, provider error, or invalid answer returns a tool error and the agent carries on. For missing choices, check the key and model ID, reload **Models**, or choose **Off**.
:::

## How chat context stays bounded

Long chats stay within the model's budget automatically:

- Tool results over **12,000 characters** become previews with a path to the full output (`tool_output_limit` changes it).
- As history grows, older large tool results are replaced with a note naming the saved file. The agent rereads them when needed.
- Older exchanges are summarized only when history still nears the budget. Recent messages and the current request stay whole.

::: diagram context-window
Drag the slider or press play. Proportions are illustrative; exact thresholds are listed below.
:::

Watch a real chat with the context ring beside **Send**; see [See what fills the context](/docs/chats#see-what-fills-the-context).

::: details Exact thresholds and recovery
| Rule | Value |
| --- | --- |
| Working ceiling | `CODEBERG_CONTEXT_BUDGET`, default 200,000 tokens, capped by the model window; half is for history |
| Earlier-turn clearing | Starts at half the ceiling for results over 1,000 characters; the four newest stay for the turn |
| Current-turn clearing | Starts at three quarters, eight results at a time; the four newest and reread results stay |
| Summary size | At most 2,000 tokens; stored in the project's `context/checkpoints/` |
| Chat output | 8,192 tokens or 15% of the window, whichever is smaller, plus a 15% margin |

Summaries run on **Models → Summaries** and appear under **Chat** in Usage. Changing that model writes fresh summaries next time. Anthropic thinking budgets also use completion space.

A context-limit error retries up to three times with less history; completed tool calls are kept. Authentication, rate-limit, and cancellation errors do not trigger this. If a request still cannot fit, trim attachments or integrations, lower effort, or use a larger window. See [window overrides](/docs/environment#context-and-tool-calling) and [Data and maintenance](/docs/storage).
:::

## Let the agent manage its context

The agent knows which results it still needs, so it can steer clearing itself:

| Tool | Does |
| --- | --- |
| `context_status` | Reports the window, clearing and summary points, last request size, and largest results. |
| `context_release` | Swaps results it no longer needs for a pointer to the saved file. Skips results under 1,000 characters. |
| `context_keep` | Keeps up to 8 results (15% of the ceiling) in full while clearing would replace them. |

The agent gets one short notice when clearing starts or usage passes 90%; it is not saved in the chat. Choices are saved per chat. Subagents and `light` models do not get these tools; automatic clearing still covers them.

## Track token usage and spend

Open **Settings → Usage** to see tokens, spend, a daily chart, per-model counts, request history, and **Export CSV**, filtered by activity and UTC date range. **Cached input** shows input tokens the provider read from its prompt cache, with cache writes beneath it; both are already part of **Input tokens**, and the CSV adds a column for each after **Output tokens**.

| Category | Includes |
| --- | --- |
| Chat | Browser chat, summaries, subagents |
| Learning | Knowledge jobs and automatic evaluations |
| Decisions | Browser `decide` calls (cache hits add nothing) |
| Browser Use | One row per finished [browser task](/docs/browser-use) |
| Not reported | Requests whose provider sent no counts |

**Spend** adds up the period by activity. Calls priced in your provider catalog use those prices; others are estimated at standard GPT-6 Luna rates ($0.10 input, $0.01 cached input, $0.50 output per million tokens) and marked **≈**.

::: details How each provider reports cached input
| Provider | Cache reads | Cache writes |
| --- | --- | --- |
| Anthropic | Reported | Reported |
| OpenAI | Reported | Chat and learning: only when the API sends them. Browser Use: always 0 |
| Google | Reported | Chat and learning: not reported. Browser Use: always 0. Gemini has no cache-write charge |
| Decisions providers | Reported when the endpoint sends cached-token details | Same |

Some provider SDKs fill in 0 when a response leaves out the cache-read count, so that request shows 0 cached. Otherwise a missing count shows as **Not reported** in request history and a blank CSV cell, adds nothing to the **Cached input** totals, and the page notes how many requests it affects. A request without a cache-write count is priced only if its model has no `cache_write` price.
:::

::: details What is not counted
- Embeddings, CLI calls, and external usage.
- Browser tasks that fail or are stopped before they finish.
- Requests whose provider sent no counts add no spend, so a figure with **Not reported** rows is low.
- Decision calls recorded before the Decisions category existed stay under Chat; Browser Use before this update is not recorded.
:::

## Embed the TypeScript agent

`AgentOptions.model` accepts an AI SDK model instance or an SDK string such as `openai/gpt-4o`. Strings use the SDK's default provider, then its gateway, and keep Codeberg's context budgeting. They are separate from launcher `provider:model` settings.

## Repair model configuration

If setup reports a YAML error, check the indicated line and column in
`models.yml`. For invalid `model-settings.json`, repair the JSON or restore
a backup. Reload after saving. Keep provider keys in your environment or
launcher configuration.

If a save is unconfirmed, reload **Models** and check the selections
before trying again. A disconnected browser can miss confirmation after
the file changes. If another edit won a conflict, reapply your changes
to the reloaded settings.
