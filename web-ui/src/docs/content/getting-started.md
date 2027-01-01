Codeberg searches your codebase and answers with source references. Five steps to your first answer:

::: checklist
- [Install](#install) Codeberg with one command.
- [Launch](#launch) it and open the browser.
- [Connect a model](#connect-a-model) and its API key.
- [Add a project](#add-a-project) directory.
- [Ask a question](#ask-a-question) and check the cited source.
:::

## Install

::: tabs
== Prebuilt
For **macOS 14+** (Apple Silicon or Intel) and **Linux x64 with glibc** (Ubuntu 22.04+):

```sh
curl -fsSL https://github.com/Midwayne/codeberg/releases/latest/download/install.sh | sh
```

The installer verifies checksums, bundles the static web UI and native libraries (no Node.js runtime needed), and links `~/.local/bin/codeberg`. Follow its PATH hint if one is printed.
== From source
From a Codeberg checkout, with the development toolchains installed:

```sh
./launcher/install.sh
```

Use this when no prebuilt release fits your platform.
:::

Windows and Alpine/musl packages are not available.

## Launch

```sh
codeberg
```

Open `http://127.0.0.1:48088` if the browser does not open by itself. Keep the terminal running; **Ctrl+C** stops Codeberg.

Until a chat model works, the app shows only these docs with a **Finish setting up Codeberg** checklist of what is missing. Fix it, restart, and choose **Check again**.

::: details Semantic search setup and skipping it
New installs use local **EmbeddingGemma 2** for semantic search. First setup needs Python 3.10+, network access, and several GB of disk. If it cannot be prepared (for example offline), Codeberg starts without semantic search and prints a warning; run `codeberg build` to retry.

To start without embedding downloads:

```sh
codeberg --no-vector
```

Exact text, file, symbol, and graph tools still work. For an embedding model that needs no Python, use `codeberg --embedding jina-onnx`; release packages include ONNX Runtime. See [Indexing and search](/docs/indexing).
:::

## Connect a model

Pick your provider, set a model your account can use, then add the key:

::: tabs
== OpenAI
```sh
codeberg config set CODEBERG_MODEL=openai:gpt-4o
codeberg config edit
```

```ini
OPENAI_API_KEY=replace-with-your-key
```
== Anthropic
```sh
codeberg config set CODEBERG_MODEL=anthropic:claude-sonnet-4-5
codeberg config edit
```

```ini
ANTHROPIC_API_KEY=replace-with-your-key
```
== Google
```sh
codeberg config set CODEBERG_MODEL=google:gemini-2.5-pro
codeberg config edit
```

```ini
GOOGLE_GENERATIVE_AI_API_KEY=replace-with-your-key
```
:::

Model names are examples. Save the file and restart Codeberg. Keep real keys out of repositories and screenshots. More options: [Models and credentials](/docs/models).

## Add a project

1. Choose **Add project → Choose folder**, or type an absolute path.
2. Confirm the directory and an optional display name.
3. Start asking while indexing runs in the background.

The folder stays on the machine running Codeberg; nothing is uploaded. Manage projects in **Settings → Projects**.

## Ask a question

Name a file, symbol, or service when you can:

```text
Trace this HTTP route to its database query. Cite each file and symbol.
```

::: flow What happens when you ask
- Index — Codeberg has already split your project into chunks, mapped symbols and calls into a graph, and, with semantic search on, embedded each chunk.
- Plan — The chat model reads your question and picks tools: semantic or exact search, symbol lookups, call traces, file reads.
- Gather — Tools run against your local index and files. Large results are saved and previewed so the chat stays within budget.
- Answer — The model writes the answer with numbered citations to files and lines. Expand any tool result to see the evidence.
:::

Type `/` for commands such as `/enhance`. A status line such as **Searching the code** shows what the agent is doing. Expand tool results to see the evidence, and check cited source before acting on an answer.

::: cards
- [Chats](/docs/chats) — Branch, recover, and run work in the background.
- [MCP servers](/docs/mcps) — Connect issue trackers, databases, and other tools.
- [Skills](/docs/skills) — Give the agent reusable instructions.
- [Troubleshooting](/docs/troubleshooting) — Fix setup and indexing errors.
:::

## Update

Codeberg looks for a new release when it starts and every six hours, and downloads it in the background. When it is ready, **Restart to update** appears in the header.

1. Select **Restart to update**, or open **Settings → Updates**.
2. Choose **Restart now**. Codeberg stops, starts the new version, and the page reloads by itself, then shows [What's new](/docs/whats-new).

Choose **Later** to keep working; the new version starts the next time you run `codeberg`. Restarting stops any answer that is still being written. Chats, projects, settings, and models in `~/.codeberg` are kept.

::: details Source checkouts, terminal updates, and limits
- In-app download and restart work for copies installed with the installer script on macOS or Linux x64.
- A source checkout shows **Update available** with the command to run instead. Stop Codeberg, run it from the checkout, then start Codeberg again:

```sh
git pull && ./launcher/update.sh
```

- You can always update from the terminal: stop Codeberg, re-run the installer, start it again, and reload open tabs.
- Downloads are verified against the release checksum. A failed or interrupted download keeps the current version; **Settings → Updates** shows the error and **Try again**.
- Once a new version is installed, older versions are removed from the install directory once no Codeberg has used them for an hour. Nothing is removed when the install directory is on a network drive. To roll back, run the installer with `CODEBERG_VERSION` set to the earlier release; it downloads that version again. Codeberg then stays on it: newer versions show with the update command instead of installing. Run the installer without `CODEBERG_VERSION` to update again.
- If a newer release comes out before you restart, Codeberg downloads it in the background. Once it is ready, **Restart now** switches to it instead. Until then **Restart now** starts the update you already have; if the newer download fails, **Settings → Updates** says so.
- A slow download keeps going; one that receives nothing for a minute fails and is retried at the next check.
- An offline check never blocks startup. Development builds do not check for updates.
:::

::: details Pin a version or change install paths
Replace the example tag with a published release:

```sh
curl -fsSL https://github.com/Midwayne/codeberg/releases/latest/download/install.sh \
  | CODEBERG_VERSION=v0.1.2 sh
```

| Variable | Default |
| --- | --- |
| `CODEBERG_VERSION` | Latest release |
| `CODEBERG_INSTALL_DIR` | `~/.local/share/codeberg` |
| `CODEBERG_BIN_DIR` | `~/.local/bin` |

Custom paths must be absolute. Previous packages stay in the install directory.
:::
