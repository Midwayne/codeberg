# R0-1 · Saved chat to first answer

[Trace](trace.txt) · [Ownership inventory](../../../../daemon-runtime-inventory.md) · [Tracker](../../../../daemon-runtime-plan.md)

**Question.** Can a read preceding the sidebar list start project work?
Yes. In this run the first handler request was the new chat's context
lookup. It shares the same initialization promise as the subsequent list.
Node registered a resource client and checked project health. No model
generation was needed to show the row. In a home with pending jobs,
queue discovery could initialize a handler even earlier.

## Read the sample

The first section records Playwright request starts with eventual response
statuses. The row marker means the synthetic title was visible to Playwright
beneath the first-visit release dialog. The harness dismissed that dialog
before opening the chat. This is an observation boundary, not a paint time.

| Before row-visible, in observed order | Dependency |
|---|---|
| HTML, index JS and CSS | Static reads |
| Setup, update, projects | Model availability, Go control and Rust catalog. No Node project handler |
| Dialog, sparkles, dist and styles assets, second update | Release UI and Go control |
| Context, commands, canvas settings twice, pins, schedules | First handler can start recovery, sampling, learning and scheduler. Direct reads need no SDK |
| Meta, learning settings, models | Meta and models consult provider availability. Learning settings read project data |
| Project status, sessions, learning activity | Rust health can initialize indexing. Node lists saved chats and reads queue activity |

The second section records Node dispatches in their own order using
diagnostics channels. These are outgoing attempts, without response data.
The two tool calls are counted separately. The search PUT reconciles the
disabled preference. It does not imply a running SearXNG process.
Browser and Node observations have no shared clock. Go's health probes,
OS processes and optional paths are mapped from source in the inventory.

The harness checks the selected project, one row, its title on open,
streamed text and the rendered demo answer. After SIGTERM and exit 0 it
compares the stored run ID to the response header and checks the response
timestamp and assistant role. IDs, query strings, headers, message contents
and absolute paths are omitted. Keep launcher stderr out of the artifact.

## Replay on Linux

The parent and tested application are both
`cf2409b0cee2aae5ec6545d07ea343c354346d93`. Only documentation and
standalone capture tools changed. Debian 13 x86-64, AMD EPYC 9V74,
2 CPU quota, 8 GiB limit, Rust 1.101.0, Go 1.27.4, Node 24.22.3,
Python 3.12, Playwright 1.62.0 and system Chromium 156.0.8078.79.
Use a source checkout and a Python environment with Playwright installed.
Run from the repository root with Chromium available as `chromium` on PATH.

```sh
set -e
out=$(mktemp -d)
cargo build --release --bin codeberg-d
(cd launcher && go build -o "$out/codeberg" ./cmd/codeberg)
npm ci --prefix agent
npm ci --prefix agent/web-ui
npm run build --prefix agent
npm run build --prefix agent/web-ui

python scripts/perf/runtime_trace.py "$out/codeberg" > "$out/trace.txt"
CODEBERG_TRACE="$out/trace.txt" python -m unittest scripts.perf.test_runtime_inventory
```

For the checked-in sample alone, run
`python -m unittest scripts.perf.test_runtime_inventory`. The source check
covers literal web and Axum routes. Review dynamic suffixes and guards
manually. Compare milestones and statuses across runs. Asset hashes and
concurrent request order may change.

The fixed fixture has one temporary project with a Python file and one
zero-turn JSON chat without summary metadata. Fresh home and browser
profile, uncontrolled OS caches, vectors off, scripted provider delay zero,
no provider credentials. A temporary xdg-open replacement hands the URL to
headless Chromium. The launcher and both servers are real. The capture is
for correctness only. R0-2 will establish timing noise without the synchronous
diagnostic writes.

## Verification and rollback

The initial checks failed with no inventory or trace. Playwright rejected a
bound list append callback and the release dialog blocked the first click.
A callback wrapper and explicit dismissal fixed both. The live journey and
offline checks passed. No installed distribution, live model, SQLite,
ONNX, or timing matrix was exercised. No production layer changed, so the
full layer suites were skipped. Revert the documentation and scripts together
to remove this instrumentation. No service, setting or data migration remains.
