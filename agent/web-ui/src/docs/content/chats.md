Chats keep your questions, tool results, and answers with their project. A response keeps running while you work elsewhere.

## Start and switch chats

A chat appears in the sidebar as soon as you send its first question. You can open other chats, Settings, or another project while it runs; return to see progress or the answer. A chat that finished while you were away shows its title in bold with a dot.

Scroll through long chat lists to reveal more rows, or use **Show more chats**. Chat search covers the full history.

| What | Kept |
| --- | --- |
| Sent questions and answers | On the server, with the project |
| Unsent drafts, attachments, queued follow-ups | In this tab only; lost on reload |
| Scroll and media position | For the eight most recently viewed chats |

::: details Loading and switching details
Recent chats reopen instantly; others may show **Loading chat…**. **Cancel** returns to the last chat; on failure choose **Retry** or **Back to previous chat**. Audio and video pause when you leave. Unread marks sync across tabs and reloads; a reply that finishes while the tab is hidden stays marked until you return.
:::

## Rename and organize chats

Open the **⋯** menu beside a chat in the sidebar:

| Action | Does |
| --- | --- |
| **Rename** | Set a title of up to 200 characters; search finds the new title. |
| **Pin** / **Unpin** | Keep it in **Pinned** at the top. |
| **Archive** / **Unarchive** | Move it to or from the archive. Schedules keep running. |
| **Delete** | Remove it for good, after confirmation. |

Wait for a new chat to appear in the sidebar before renaming it.

::: details How chats get their titles
A new chat is titled with its first question, without its closing punctuation once the answer finishes. If that question is more than six words, more than one line, or over 60 characters, the model names the chat in a few words while it answers. After your third question, the model renames every chat as the topic settles, even when a short first question was kept as the title. Messages a scheduled follow-up sends do not count as questions. Titles use the model chosen for **Summaries** in **Settings → Models**, or the chat's own model when Summaries follows the chat model. Either way they run at the lowest effort that model offers, whatever effort you chose for it. Pick a small, cheap Summaries model to keep titles inexpensive. Each title is one short request that sends only your questions, not the answers, and counts under chat in **Settings → Usage**. The answer never waits for its title, which usually appears in the sidebar within a few seconds. A title that arrives after you send another question is dropped. The title is asked for once the model starts answering, so an answer that fails before then costs no title request. A stopped answer still gets its title if the model had started answering. A failed answer does not, and the chat is named when you retry. Regenerating an answer reuses the title already requested for the same questions, even if it arrives after the new answer starts, and asks again only if the last one failed. Chats you rename, branches, and chats that start with only an attachment keep their titles. If naming fails or takes over 20 seconds, the chat keeps its current title.
:::

## Pin messages in a chat

Pin any question or answer to find it again without scrolling.

1. Hover a message (or focus it) and choose **Pin message** under it.
2. A pin button with the number of pins appears at the top right of the chat, beside the canvas button when the chat has one.
3. Select it to list every pin; select one to jump to that message.

Unpin with **Unpin message** under the message, or the unpin button beside it in the list. Pinned questions keep their pin button visible.

To keep the pin and canvas buttons from covering the chat, select **Hide chat actions** (the arrow beside them). They fold into one small button that shows the number of pins; select it to bring them back. Codeberg remembers the choice in this browser.

::: details Pin limits
- Pins are saved with the chat and kept across reloads. Another open tab shows new pins after you reopen the chat there. Branches start with no pinned messages.
- Pin and unpin are unavailable while a response is running.
- **Regenerate** replaces the latest answer, so its pin is dropped.
- A pin that fails to save is undone and a note under the pin button says why.
:::

## Search your chats

Select **Search** in the header (**⌘K / Ctrl+K**) to search titles, questions, and answers across every chat in the project, archived ones included. Pick where to look under the search box:

| Choice | Searches |
| --- | --- |
| **All chats** | Every chat. Type to see results. |
| **Pinned chats** | Only chats pinned in the sidebar. Lists them all before you type. |
| **Pinned messages** | Only messages pinned inside chats. Lists every pin before you type, so you can browse them across chats. |

Select a result to open its chat at that message. The choice resets to **All chats** when the search closes.

## Branch a chat

Branching copies a conversation into a new chat so you can try another direction.

| Control | Copies |
| --- | --- |
| **Branch chat**, beside **New chat** | The whole conversation |
| **Branch from here**, under a message | Up to that message, with its answer |

The branch opens at once, marked **(branch)** with a **Branched from** line. Both controls wait until the response finishes. If saving fails, keep the tab open and choose **Retry save**. Schedules and background jobs stay with the original chat.

## Choose a model for one chat

Each chat starts on **Default**, the model saved in **Models**.

1. Open the model menu beside **Send**.
2. Pick a model, and an effort if offered. Models are grouped by provider.
3. Send. Choose **Default** to follow the global model again.

The choice applies from the next message, is saved with the chat, and is copied to branches. Other chats are unaffected.

::: details Edge cases
- Attachments follow the chat's model. Models that cannot read the chat's earlier files are marked **can't read this chat's files**.
- If the model leaves `models.yml`, the chat runs on the default and returns to it if the model comes back.
- A change that fails to save reverts and shows **Not saved**; a new chat saves its choice with the first message.
- Summaries and subagents set to **Same as …** follow the chat's model. Scheduled follow-ups use the model of the turn that scheduled them. Learning and evaluations use **Models**.
:::

## Stop, retry, or regenerate

| Action | Does |
| --- | --- |
| **Stop** | Stops the response and cancels its model calls, summaries, web requests, and cooperative tools. |
| **Retry** | Reconnects to the run, or starts again if it failed. |
| **Retry save** | Saves chat history without asking the model again. |
| **Regenerate** | Starts fresh and replaces the latest answer. |
| Close the tab | Disconnects; the run continues while Codeberg runs. |

One search runs per chat; follow-ups queue behind it. Completed tool actions cannot be undone. The same chat can be open in several tabs; reload older tabs if another one sends a question.

## See what fills the context

After the first request, a ring beside **Send** shows how much of the model's window the last request used. Select it for an estimated breakdown (instructions, project context, tools, conversation, tool results, summary, attachments), marks for where clearing and summaries start, and counters such as requests, summaries, and prompt-cache share. It updates while the agent works and excludes subagents. See [How chat context stays bounded](/docs/models#how-chat-context-stays-bounded).

## Scheduled work

A **Scheduled** button appears in a chat's header when it has schedules or background jobs. It lists them with cancel actions; a green dot means work is pending. Scheduled replies stream into their chat automatically under a **Resuming scheduled task…** divider. **Settings → Scheduled runs** shows every chat in the project. See [Schedule a follow-up](/docs/tools#schedule-a-follow-up).

## Recover a connection

Codeberg reconnects up to three times on its own. After that, reopen the chat or choose **Retry**; saved events rebuild the answer without repeating completed calls.

| Message | Do |
| --- | --- |
| **Chat changes aren’t saved yet** | Keep the tab open, fix the connection or disk space, then **Retry save**. |
| **This chat has an active search** | Reconnect or stop it before asking something else. |
| **Chat history changed in another tab** | Reload the chat first. |
| Stop cannot be confirmed | Reconnect and try again. |

If you reconnect while Codeberg is saving a new question, the answer waits for that save. If the save fails, check disk space and choose **Retry** once the problem is fixed. If you choose **Stop** while that save is still in progress, the search stops without calling the model.

Restarting Codeberg interrupts running searches. Partial output stays in the chat. If recovery itself stops, reopen the chat after restarting. Codeberg keeps the interruption notice only once. Start a new search to continue.

A tool with a saved start and no outcome may have run, so check before retrying Browser Use or MCP writes. Reconnection needs the normal built web UI.

## Dictate a message

Choose the microphone button beside **Send** and speak; words appear in the message box as you talk and join any text you already typed. Choose it again to stop, then edit and send as usual. Typing, clicking in the message box, choosing a slash command, or sending also stops dictation and keeps the text as it is.

::: details Browser support and privacy
The button appears only in browsers with speech recognition, such as Chrome, Edge, and Safari; Firefox does not offer it. The first time, allow microphone access when the browser asks. If you blocked it, allow the microphone in the browser's site settings and reload.

Chrome and Edge keep dictation on your device when they have a speech model for your language, and fetch one in the background the first time; until then, and in other browsers, the browser maker's speech service (for example Google or Microsoft) turns the audio into text. Codeberg receives only the text, never the audio. Recognition follows the browser's language setting.
:::

## Use slash commands

Type `/` in the composer to list commands. Each applies to its own message only.

| Command | Gets you |
| --- | --- |
| `/enhance <request>` | A brief for a coding agent, with impacted files and checks. Nothing changes. |
| `/dumb <question>` | A plain-language answer without code or jargon. |
| `/solo <request>` | A thorough answer from the main agent alone, without subagents or mid-way questions. |

```text
/dumb why did sign-ups drop last week?
```

::: details More on /dumb and /solo
`/dumb` still searches code and, with a [database MCP](/docs/mcps#database-mcp), can query real numbers; only the reply is simplified.

`/solo` keeps the investigation in one place, so broad questions take longer. When a request is ambiguous it states the reading it chose and lists open questions at the end. With a database MCP it runs read-only, time-bounded queries without asking and shows each one; writes still wait for your yes. To turn subagents off everywhere, use **Models → Subagents**.
:::

## Read answers

- Tool calls, subagent runs, and reasoning fold into one line in the reply, such as **3 tool calls · 1 subagent run**. It shows **Running…** while work continues and **In background** while background subagents run. Select it to open the **Activity** panel beside the chat (over the chat on narrow screens); close it with **×**, **Esc**, or the same line.
- Hover or focus a numbered citation for its path and lines. Click it to open the **Source** panel: the whole file with the cited lines highlighted. Close it with **×** or **Esc**.
- Drag the inner edge of the chats sidebar, the **Activity** panel, or the **Source** panel to resize it. Each keeps its width in this browser. Double-click the edge to restore the default width, or focus it with **Tab** and use the arrow keys. Panels resize on wide screens only; on narrow screens they keep a fixed width.
- Scroll up to stop following new output; scroll to the bottom to resume.
- Links in answers ask **Open external link?** first.
- Search these docs with **⌘K / Ctrl+K**, no project or model needed.

::: details Source panel limits
- The panel shows the file as it is now, not as it was when the answer was written. In an older answer, the highlighted lines may not be the code the answer meant if the file was edited since.
- It tells you when the cited lines are past the end of the file, or the file is no longer in the project.
- Files over 64 KiB open at a window around the cited lines; the header shows which lines, or that a very long line is cut off.
- When several repositories in the project have the same path, it shows the copy that still has the cited lines and names the others.
- The copy button copies the citation, path and lines.
- A citation inside the **Activity** panel opens over it; closing the source returns to Activity as you left it.
:::
