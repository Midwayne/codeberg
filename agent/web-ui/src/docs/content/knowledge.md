Knowledge comes from answers you confirm. It is per project and works through chat context; no model is retrained. For training data, see [Learning](/docs/learning).

## What knowledge keeps

| Kind | Example |
| --- | --- |
| Services | How authentication is organized |
| Flows | How checkout reaches the payment provider |
| Concepts | What a domain-specific state means |
| Debugging findings | Why a retry failed, and the source that shows it |
| Procedures | How to find live orders: which tables, tools, and rows to skip |

Findings keep their source references. The agent still checks current code before relying on them.

With **Automatic source refresh** on, Codeberg watches cited files inside the current project roots. It stops watching a directory when no findings cite files there or the root leaves the project. Setting up these watches does not require Git. Periodic checks still use Git versions when available.

## When findings are saved

Rate an answer to teach Codeberg. The learning model turns it into claims quoted from the current source.

| Rating | Saved |
| --- | --- |
| **Solved** | Quoted claims, plus a [procedure](#teach-codeberg-a-procedure) if the chat taught one. If nothing can be quoted, the answer itself is kept as a low-confidence **confirmed answer**. |
| **Mostly correct** | Quoted claims at medium confidence, and procedures. A reason that disputes a claim keeps it out. |
| **Partially useful**, **Not useful** | Nothing. Lowering a rating withdraws what was saved. |

## Teach Codeberg a procedure

A procedure is a way of getting something done: a series of tool calls, a query with specific joins, an MCP sequence. It need not be in the code.

1. Walk the agent through the task in one chat. Correct its queries and state rules, such as `always skip deleted customers`.
2. When the result is right, rate the final answer **Solved** (or **Mostly correct** with what to change).
3. It appears under **Procedures** and is offered first in new chats when a request matches.

State prohibitions plainly, such as `never query the primary database`. Teaching the same task again updates the procedure.

::: details What a procedure contains
| Section | Contents |
| --- | --- |
| When to use | The kind of request it answers |
| Inputs needed | What a new request must supply |
| Steps | Tool calls the agent made, with their inputs, or your quoted words |
| Done when | What a correct result looks like |
| Rules and Never | Your stated constraints, quoted |

Anything not tied to a tool call or your words is dropped. The learning model reads the last 8 messages and 40 tool calls, so teach one task per chat. Procedures are not tied to files, so code changes do not hide them. Turn off the **Procedures** category to stop them.
:::

## How you work

**Learn how you work** keeps short notes about you, apart from codebase findings: preferences ("show the SQL"), workflows, conventions ("active means ordered in the last 90 days"), your team, current projects, and where things are tracked.

```text
remember that amounts are always in USD
```

The agent saves it at once and confirms; say `forget that` or correct it to change it. Notes also come from reasons you write when rating an answer.

::: details Rules for notes
- Every note quotes your own words; files, tools, and web pages can never create one.
- Chat summaries, task state, and facts readable from code are not saved.
- New chats get the 24 newest notes with dates; the newer wins a conflict. At most 40 are kept.
- `remember` needs no learning model. Notes from rating reasons need **Record chats and feedback** and a learning model.
:::

## Change what is saved

Ask the agent what it remembers about how you work, and say `forget that` or correct a note to change it. Findings about the codebase update themselves as the code changes.

::: details When saved files cannot be read
If the learning settings file cannot be read, or a switch in it has an invalid value, learning is paused and your switches return to their defaults; the unreadable file is kept beside it as `settings.json.corrupt-…`. Unreadable note files are set aside the same way.
:::

## Share memory with other agents

A **memory pack** lets agents that cannot read your code, such as a general-purpose assistant with database or API access, answer with what Codeberg has learned. It is off until you turn it on.

::: flow How the pack stays current
- Learn — When Codeberg saves or refreshes a finding, the same learning-model call also writes its portable form: tables and fields and what their values mean, query templates, API endpoints and parameters, rules, concepts, and caveats. No extra call.
- Procedures — Taught procedures are converted directly from their steps, recorded tool inputs, and your rules, with no model call.
- Check — Names such as `orders.status`, `customer_id`, or `/v1/orders` must appear in the finding or its confirmed answer; lines naming anything else are dropped, along with source file paths.
- Publish — The pack file is updated. Findings that go stale or are removed leave the pack.
:::

1. Choose a learning model in **Models**.
2. In **Settings → Learning**, turn on **Share memory with other agents**.
3. Optionally turn on **Include how you work** to add your work-style notes.
4. Point the other agent at the file path shown under the switch, or use **Download Markdown** or **Download JSON**.

## Port existing knowledge

When you turn sharing on, findings you already have are ported in the background, six per learning-model call, starting with the highest-confidence ones. The settings page shows how many are still waiting. Procedures are ported at once without a model call. A catch-up check also runs every 30 minutes while Codeberg is open, for findings saved before sharing was on or changed since.

Only the Codeberg app writes the pack, and only while it is open.

::: details What a pack contains
| Part | Contents |
| --- | --- |
| Source versions | The commit each repository was checked at |
| Data, APIs, Procedures, Rules, Concepts | Rewritten findings with facts, a field table, steps, example queries or requests, and caveats |
| How the user works | Your notes, only with **Include how you work** |
| Guidance | How the reading agent should treat confidence, caveats, and placeholders |

Each entry says whether it was checked against code or confirmed by a person, and its confidence. A finding waiting to be ported is left out and counted as waiting; the pack never shows an older version of a changed finding. Findings need the learning model; without one, only procedures and notes are added. A finding the model could not port, or a batch that keeps failing for a reason other than an outage, is set aside and retried when it changes; the rest keep being ported. If the model is unreachable, rate-limited, or rejects its key, porting pauses and resumes on its own, retrying after 1, 2, 4, 8 and 16 hours.

A finding that goes stale, or whose category or **Codebase knowledge** you turn off, leaves the pack but keeps its ported entry, so it returns without another call. Turning off **Share memory with other agents**, or pausing learning with **Enable learning**, removes the pack files, so other agents never read memory that is no longer kept current; ported entries are kept. Remembered and forgotten notes reach the pack at once.

Secrets that look like keys, tokens, and passwords are redacted, but review the file before sharing it: examples can contain real table names and queries. The file stays on this computer; Codeberg does not send it anywhere.
:::

## Memory settings

All switches are in **Settings → Learning** for the selected project. Choose the learning model in **Models**; without one, saved memory is still used but nothing new is learned.

The card at the top shows learning spend across all projects for the last 7 days, a gauge of how much the current switches can spend, and which features are running. Finer switches are folded under each component's **options**; **How it works** opens the details.

::: details How spend is estimated
Calls with prices from your provider catalog use those prices. Calls without prices are estimated at standard GPT-6 Luna rates and marked **≈**:

| Tokens | USD per million |
| --- | --- |
| Input | $0.10 |
| Output | $0.50 |
| Cached input | $0.01 |

Calls whose provider reported no usage cannot be priced; the card counts them and still marks the total **≈**.

The monthly figure is the daily pace since the first learning call in the last 7 days, times 30. **Settings → Usage** still shows tokens only.
:::

| Switch | Does | Cost |
| --- | --- | --- |
| **Enable learning** | Master switch; off pauses everything and keeps data. | — |
| **Learn how you work** | Work-style notes, `remember`, `forget`. | One call per rating with a reason |
| **Codebase knowledge** | Turns knowledge on; off disables the switches below it. | — |
| **Learn from confirmed answers** | Save findings from **Solved** / **Mostly correct**. | Up to two calls per rating |
| **Use knowledge in chats** | Add up to 24 finding titles and let the agent search findings. | Chat context |
| **Automatic source refresh** | Recheck findings when cited files change. | One call per changed finding |
| **Daily reports** | One reviewable report a day that merges duplicate findings and links related ones; off by default. | One call per report |
| **Knowledge categories** | Which kinds are saved and recalled, including **Procedures**. | — |
| **Share memory with other agents** | Keep a [memory pack](#share-memory-with-other-agents) current for agents without the code; off by default. | Longer learning replies; one call per six existing findings |
| **Include how you work** | Add work-style notes to memory packs; off by default. | — |
| **Codebase learnings** | [Study the code](#study-the-codebase-before-you-ask) before you ask and give chats the notes; off by default. | One study when the code changes, at most daily; notes add chat context |
| **Learning history** | Local history of earlier investigations. | — |
| **Record chats and feedback** | Save answers and ratings; all learning needs it. | Disk only |
| **Use history in chats** | Let the agent search earlier attempts. | Chat context |

::: details Common setups
| Goal | On | Off |
| --- | --- | --- |
| Learn as much as possible | Everything except **Daily reports** | — |
| Use what is saved, no new calls | **Codebase knowledge**, **Use knowledge in chats** | The learning, refresh, and **Daily reports** switches |
| Code findings, no personal notes | Knowledge switches, **Record chats and feedback** | **Learn how you work** |
| Save nothing new | — | **Record chats and feedback** |

`CODEBERG_LEARNING_USE=false` turns off the whole subsystem after a restart and keeps stored data.
:::

## Study the codebase before you ask

**Codebase learnings** has Codeberg study a project's code in the background, before any question, and gives every chat the notes. It is separate from the knowledge above, which only comes from answers you rate, and from daily reports, which only reorganize those findings. It is off until you turn it on.

1. Choose a learning model in **Models**.
2. Open **Settings → Learning** and turn on **Codebase learnings**.
3. The first study starts within a few minutes; choose **Study now** to start it at once.

::: flow How a study works
- Explore — The learning model reads the project with the same read-only code tools chats use: architecture, entry points, core modules, configuration.
- Write — Once it has spent its budget, it must stop exploring and write notes: overview, a map of where things live, main flows, conventions, and gotchas, citing paths.
- Use — New chats get the notes, marked with the commit they describe. The agent uses them to know where to look and checks current code before relying on a detail.
- Refresh — When a repository's commit changes, the project is studied again, at most once a day.
:::

Read the current notes under **Read the notes chats receive**. A failed study keeps the earlier notes and is retried after six hours; the error shows beside **Study now**.

::: details Costs and limits
- One study spends up to 16,384 learning-model output tokens exploring (change with `CODEBERG_CODEBASE_STUDY_TOKENS`), plus the files it reads as input and up to 8,000 tokens of notes.
- It makes at most 40 tool calls, and each tool result is cut at 8,000 characters, so a very large project is studied in outline.
- It stops exploring once it fills about 60% of the learning model's context window, and drops its oldest tool results if needed, so a small-window model writes shorter notes instead of failing.
- Chats receive up to 24,000 characters of notes as context on every turn.
- Studies run only while Codeberg is open, in the app, one at a time per project. Turning the switch off stops sending notes to chats and keeps the saved notes.
:::

## Keep knowledge current

Each finding remembers its cited files and their contents, so it can follow the code:

::: loop 2 A finding's life
- Confirm — You rate an answer **Solved** or **Mostly correct**; claims quoted from current source are saved.
- Recall — New chats see the finding and can build on it, still checking current code.
- Code changes — A cited file changes, and the finding is hidden from chats at once.
- Refresh — With **Automatic source refresh** on, it is rewritten from what the new code still supports; disproven claims are dropped. If nothing can be confirmed, it stays **needs verification** until a new confirmed answer repairs it.
:::

A later confirmed answer on the same topic replaces a finding rather than adding a duplicate.

Refresh only follows cited files. If behavior moved elsewhere, ask again and rate the new answer. Work-style notes change only when you say so.

## Why an answer was not saved

A **Solved** answer is nearly always saved. When it is not:

| Cause | Fix |
| --- | --- |
| A newer retry of the same question is unrated or rated lower | Rate the latest answer |
| Its finding went stale; old answers are not re-saved | Ask again and rate the new answer |
| No learning model, switch off, or every category off | Check **Models** and **Settings → Learning** |
| The learning model request failed | It retries automatically, and after an outage it tries again later, waiting 1 hour, then 2, 4, 8 and 16 |

A **Mostly correct** answer is skipped when nothing can be quoted from the files consulted. A learning model with a larger context quotes more reliably.

::: details Read the trace log
Skipped saves are logged in `projects/<id>/logs/learning-agent-trace.log`. Search for `extraction_skipped` and read `reason`:

| `reason` | Means |
| --- | --- |
| `no_current_source_evidence` | No consulted file could be read. |
| `latest_attempt_not_confirmed` | The latest answer is not rated **Solved** or **Mostly correct**. |
| `model_returned_none` | The model declined; see `model_reason`. |
| `claims_not_grounded` | No quote matched current code. |
| `own_artifacts_already_current` | Already up to date. |

`confirmed_answer_saved`, `procedure_saved`, and `procedure_skipped` record the other outcomes; `model_response` shows raw output. Remove private source before sharing the log.
:::

## Review daily reports

The **Daily reports** card in **Settings → Learning** holds the switch and the reports, newest first. Each report shows its status: **Needs review**, **Applied**, **Dismissed**, **Undone**, or **No longer in effect**.

1. Click a report to open it in place.
2. Open a change to compare its finding before and after.
3. Choose **Apply** to use the changes, or **Dismiss** to drop them. Applied reports offer **Undo**.

**Make a report now** makes one without waiting for the next day; it needs a learning model in **Models**. Invalid suggestions are left out, and merges that would lose a claim become links. Clicking it again while a report is being made does not start a second one.

An applied report stays in effect only while the findings it changed stay the same. If a report's latest decision file cannot be read, the report is treated as undone or dismissed, never re-applied. When one of them is saved again from a newer answer, or refreshed after its code changes, the report shows **No longer in effect** and the original findings are used again; make a new report to tidy them.

A report fails when the model returns no JSON, or when the learning model cannot be reached after several tries; check the learning model and try again.

## Costs and persistence

Learning uses learning-model tokens, and recalled knowledge adds chat context; see **Settings → Usage**. Deleting only indexes keeps knowledge and notes; deleting the project's full history removes both. See [Data and maintenance](/docs/storage).
