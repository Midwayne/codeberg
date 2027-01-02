Results come back to your chat as text and visited URLs.

## Set up

1. Install [uv](https://docs.astral.sh/uv/getting-started/installation/) and Chrome or Chromium on the machine running Codeberg.
2. Declare `inputs: [text, vision]` for the browser model in [models.yml](/docs/models#add-a-model-catalog).
3. Turn on **Settings → Tools → Browser Use** and send a new message:

```text
Open https://example.com and report the page title.
```

First use installs `browser-use` 0.13.11, which needs network access and writable cache folders. uv fetches Python 3.11+ only if none is installed; Browser Use may download Chromium.

On Linux without a desktop, run headless:

```sh
CODEBERG_BROWSER_HEADLESS=true codeberg
```

## Choose the browser model

It uses your chat model by default. To use another, export before starting:

```sh
CODEBERG_BROWSER_MODEL=openai:your-model-name codeberg
```

It must be an `openai`, `anthropic`, or `google` model declared with vision in the catalog, even with screenshots off. A text-only chat model can still delegate to it. If uv is not on PATH, export `CODEBERG_BROWSER_UV=/absolute/path/to/uv`. Browser variables are environment only.

## Screenshots

**Settings → Tools → Browser vision** (off by default) lets the browser agent see screenshots; otherwise it reads page content. Changes apply to the next task.

## Keep and reuse a browser

Each task gets a fresh temporary profile and closes it when done, unless you ask:

```text
Open https://example.com and leave the browser open so I can inspect it.
```

| Ask | Does |
| --- | --- |
| "Continue in that browser" | Reuses its tabs, cookies, and logins |
| "List my retained browsers" | Shows this chat's open sessions |
| "Close that browser" | Closes it and deletes its files |

::: details Session rules
A kept session uses its original model and is only usable from its own chat (not branches). It costs nothing while idle and never expires, but closes when you close it, delete its chat or project, turn off Browser Use, or quit Codeberg. Session IDs do not survive a restart.
:::

## Stop or recover

There is no Codeberg time or step limit on a task; Browser Use and provider timeouts still apply. **Stop** or a failure closes that task's browser. Results say whether the task completed, stopped short, or failed.

> **Cancelling cannot undo completed actions.** Browser tasks can fill forms and reach local apps, including localhost. Say what actions are allowed, and check the site before retrying an interrupted write.

`CODEBERG_WEB_USE=false` turns off all web tools. Setup errors: [Troubleshooting](/docs/troubleshooting#browser-use-does-not-start-or-finish).

## Privacy and costs

The worker and browser run locally and never use your personal profile. Your model provider receives the task, page content, and screenshots if enabled. Browser Use calls cost provider tokens. Each finished task is recorded under **Browser Use** in **Settings → Usage**, and **Settings → Tools** shows the last 7 days' spend under the switch. Tasks on a model without catalog prices are estimated at GPT-6 Luna rates and marked **≈**; failed or stopped tasks are not counted. Browser Use Cloud, telemetry, and sync are off. Temporary files last until the session closes. See [Data and maintenance](/docs/storage).
