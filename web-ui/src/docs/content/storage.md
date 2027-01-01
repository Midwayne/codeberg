Your source stays where it is. Codeberg keeps settings and derived data in `CODEBERG_HOME`, normally `~/.codeberg`. Treat it as private: chats, context, and logs can contain source and attachments.

## Run one instance per home

The launcher locks the home directory while Codeberg runs. Starting another
instance against the same home can otherwise run a scheduled tool twice.
If the launcher reports that Codeberg is already running, use the existing
window or stop that instance before starting again. Closing a tab leaves
the launcher running.

For a separate instance, choose a different local directory with
`--home` and unused ports. The filesystem must support directory locks.
Older launchers and manually started components may bypass this check.
Stop them before opening the same data. No lock file needs to be deleted.

## Local storage

```text
~/.codeberg/
  config, models.yml, model-settings.json, tool-settings.json
  mcp.json, skills/, projects.json
  projects/<id>/
    web-sessions/   saved chats, runs, schedules, jobs, working lists
    context/        retrieved text, summaries, script output
    learning/       history, knowledge, datasets, evaluations
    canvas/         drawings
    rust-index.rust-v2   cached vectors (half precision; a v1 cache is converted once)
    index/               cached symbols, file hashes, source ranges and graph data
    logs/
    mcp.json, skills/, spec.yml
  usage/, logs/
```

**Settings → Projects** shows exact IDs and paths. Themes are stored in the browser.

::: details Runs, restarts, and schedules
- Each run's journal records tool starts, outcomes, and events, up to **32 MiB**; reaching it stops the run with an error.
- After a restart, saved outcomes remain but interrupted generation does not resume. A tool start with no outcome may have run. See [Recover a connection](/docs/chats#recover-a-connection).
- [Scheduled follow-ups](/docs/tools#schedule-a-follow-up) survive restarts. Deleted chats are never recreated by them.
- The project's schedule queue keeps prompts and status after cancellation; delete the full project history to erase it.
- Deleting a chat removes its journals, working list, and context choices. Running work blocks deletion.
- Summaries are reused only while messages and model settings match; originals stay in `web-sessions/`.
:::

## Browser files

Browser Use keeps temporary profiles and downloads outside project storage until the session closes (or the OS clears them after a crash). uv caches its packages separately. See [Browser Use](/docs/browser-use).

## Data sent to services

Adding a project uploads nothing. Each service you configure receives what its requests need:

| Service | Receives |
| --- | --- |
| Chat or learning provider | Prompts, source excerpts, history, attachments |
| Remote vector store | Vectors |
| MCP server | Tool inputs |
| Web search and fetch | Requests to those destinations |
| Browser Use provider | Task, page content, screenshots if on |

Codeberg's own services bind to loopback. These docs are bundled and need no network.

## Back up or move data

Stop Codeberg, then copy its home, including `projects/`, to keep chats and knowledge. Back up your repositories separately. Changing `CODEBERG_HOME` points at another home without moving data. Moving a project directory gives it a new identity.

When restoring a run, Codeberg checks shared messages against their
saved checksums. A damaged journal message or invalid reference can
prevent the affected project from opening. Other projects remain usable.
Stop Codeberg and keep a copy of the affected home. Restore
the project data from a known good backup as a unit. Mixing files from
different backups can leave a run without its messages.

## Free up space

Open **Settings → Free up resources**, choose what to remove, and check the bar for how much space it frees. **Settings → Resource usage** shows memory and disk.

If the daemon restarts and the app cannot reconnect, a local worker collects
samples while the app retries every 30 seconds. The chart may briefly show
no history when the collector changes.

The resource monitor keeps up to 360 samples from the past hour. If you set the
clock back, the next sample clears readings dated in the future.

| Action | Removes | Keeps |
| --- | --- | --- |
| **Delete indexed files only** | Catalog entry, search indexes | Chats, knowledge, config, source |
| **Delete entire history, including knowledge** | All saved project data | Source, shared models, keys, usage, extensions |
| `codeberg clean-index` | Index caches | Chats and learning data |

Delete through the app while it runs so it can check for active work; cancel background jobs first. Rebuilding indexes may need another embedding pass. See [Projects](/docs/projects#delete-a-project).

If deleting a JSON chat fails, check that Codeberg can write to the project
data directory. Retry **Delete chat** from the sidebar after restoring
access. Leave the chat and attachment files together.

## Optional SQLite chat storage

The Rust backend handles JSON and SQLite chat storage directly without any
external worker or Node.js runtime. Existing JSON chats stay in place.

**Settings → Free up resources** counts and removes old chats in JSON
storage only. For SQLite, delete individual chats from the sidebar.
A zero count in the cleanup preview can still mean you have saved chats.

Set `CODEBERG_SESSION_BACKEND=sqlite` only for empty or previously converted
SQLite stores. Keep backups private, and never open a converted SQLite
directory in an older pre-SQLite client.
