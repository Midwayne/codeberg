# R0-2a · Launch and answer noise

[Migration plan](../../../../daemon-runtime-plan.md) · [Raw samples](samples.jsonl) · [Summary](summary.json)

**Question.** How different can two builds of the same code look when a
user opens saved history and asks a question? The primary measurement is
launcher start to the first saved row. Also check time to open the chat,
first streamed answer text and persisted completion. This experiment
establishes a local reference for comparisons. It changes no runtime code.

## Results in milliseconds

All 10 launches and 20 answers passed. The two builds used identical
application sources. The first row varied by up to 583 ms within a pair.
Small differences on this host need more trials before drawing conclusions.

| Milestone | A median | B median | Median absolute paired difference | Largest absolute difference |
|---|---:|---:|---:|---:|
| First saved row | 1947.44 | 1619.15 | 435.74 | 583.35 |
| Chat open | 2242.84 | 1831.04 | 448.14 | 527.45 |
| Launch to first text | 2939.44 | 2566.45 | 450.49 | 687.84 |
| Submit to first text | 654.40 | 526.90 | 57.10 | 184.00 |
| Submit to saved answer | 927.50 | 752.50 | 116.50 | 275.50 |
| Repeat submit to text | 311.20 | 273.50 | 33.40 | 101.60 |
| Repeat submit to saved answer | 578.70 | 470.30 | 70.30 | 174.20 |

## Reproduce

Use Linux with Python Playwright and Chromium on PATH. Build the release
daemon, launcher, agent and SPA in two source trees. Each tree needs its
own built assets. Use a Go launcher outside an installed distribution so
the launcher selects the supplied checkout. From a checkout containing
the harness, run this command with the two launcher and source paths.

```sh
python -m scripts.perf.runtime_bench \
  --a "$LAUNCHER_A" "$CHECKOUT_A" --b "$LAUNCHER_B" "$CHECKOUT_B" \
  --pairs 5 --chats 90 --inputs 51 --out "$NEW_RESULTS_DIRECTORY"
```

The output directory must be new. Each trial appends one JSON line. A
failure records the exception class and stops the comparison. Keep failed
results separate when retrying. The summary requires both builds in every
pair. It reports milliseconds, with paired deltas calculated as B minus A.
The median absolute difference describes typical noise. The maximum is
the largest difference observed in this small sample, not a confidence
bound. Recalibrate on the target host before setting regression limits.

For this run A was the working checkout and B an independent extraction
using `git archive`. Both used `d01254b04d50fa04892d161eeac730a29683123d`
for the application. Build commands in each checkout were equivalent to

```sh
cargo build --release --locked --bin codeberg-d
(cd launcher && go build -o "$LAUNCHER" ./cmd/codeberg)
npm ci --prefix agent
npm ci --prefix agent/web-ui
npm run build --prefix agent
npm run build --prefix agent/web-ui
```

Debian 13 x86-64, AMD EPYC 9V74, two CPU quota and 8 GiB limit.
Go 1.27.4, Rust 1.101.0, Node 24.22.3, Python 3.12.14,
Playwright 1.62.0 and Chromium 156.0.8078.79. No extra browser throttling.
The launcher used `--no-vector` and the demo provider with zero injected
delay. Each launch received a fresh temporary home, one synthetic Python
file, a fixed project ID and 90 JSON chats without metadata sidecars.
Each chat held 51 alternating message records. The newest chat had a
fixed title. The harness used a clean browser context in one running
headless Chromium instance per comparison. OS caches were uncontrolled.
Order alternated AB, BA, AB, BA, AB.

## Measurement boundaries

- **Launch.** The monotonic clock starts just before the launch helper
  prepares the browser handoff and spawns Go. The launcher prints its
  ready line after daemon health succeeds. The harness polls the captured
  log and xdg-open marker every 5 ms. `healthy_proxy` includes launcher
  overhead and polling. `handoff` measures receiving the URL.
- **Browser.** HTML response end, first paint and request times use
  Performance APIs. The browser clock is aligned to the midpoint of a
  Playwright round trip. `first_handler_request` is the earliest completed
  project handler request's start among the known launch routes.
  `list_request` and `list_response` bound the session list transfer.
  Server-side initialization and queue recovery can overlap these calls.
- **Interaction.** `row` marks the first animation frame with a sidebar
  row in view. The first-visit dialog can still cover it. `open` includes
  dismissing the dialog, clicking the row, loading its record and observing
  the selected state. Check project header, count, order and title.
- **Answers.** `first_*` and `warm_*` start at the Enter key on the same
  chat. Headers indicate HTTP admission. The current Node server is already
  running, so there is no separate worker-ready handshake or idle exit.
  A cloned response measures the first nonempty SSE text delta, excluding
  reasoning and tool calls. `launch_to_token` includes the scripted UI
  actions before the first submission.
- **Persistence.** `saved` includes stream completion and a JSON read
  validating the matching run, response timestamp, message count and
  assistant text. The harness compares streamed and stored text for each
  turn and verifies the second run again after clean shutdown. This gives
  an upper bound on observing persistence, not a power-loss test.

## Checks and limits

Run `python -m unittest scripts.perf.test_runtime_bench scripts.perf.test_runtime_inventory`.
The fixture test initially failed before the shared module existed.
A smoke run exposed Playwright cleanup warnings from waiting on
`response.finished()`. Reading the body also supports text comparison and
removed the warnings. Smoke trials during compilation are excluded.
The original R0-1 live replay passed with the extracted fixture.
Production suites were skipped because only standalone measurement
scripts and developer documentation changed.

These measurements cover a fresh JSON home with a saved project. Keep
empty homes, upgrade, restart, SQLite, vectors and fault injection separate.
R0-2b covers browse and edit, R0-2c covers process and job measurements,
and R0-2d covers the remaining fixture matrix. Revert the harness change
to restore the standalone R0-1 script. No production rollback is needed.
