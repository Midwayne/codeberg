# R0-2c · Process accounting and a due job

[Raw samples](samples.jsonl) · [Summary](summary.json) · [Plan](../../../../daemon-runtime-plan.md)

**Question.** Can we separate launcher, server and browser usage and
measure the delay when a scheduled prompt is due during two running chats?
This smoke run verifies the instrument. Its two-second idle phases are too
short for performance conclusions.

## Reproduce

Use [the launch setup](../../R0-2a/unchanged/README.md) with Linux procfs,
psutil 7.2.2 and Playwright 1.62.0. Parent and application under test
`1c081739`. Same host and versions as R0-2a, uncontrolled OS caches,
fresh browser profile and JSON homes, vectors off. Run at the repository root.

```sh
python -m scripts.perf.runtime_idle "$LAUNCHER" --seconds 2 --interval 1 --out "$NEW_DIRECTORY"
```

Omit both timing options to sample every five seconds for 600 seconds
per idle phase. Raw data is flushed after each observation. The application
runs with one saved chat in a fresh project. Chromium uses an isolated
profile with its own loopback debugging port. Playwright connects without
its default emulation. Confirm the document visibility state before and
after each phase. Keep one blank tab when the Codeberg tab closes.

Each process tuple contains cumulative user plus system CPU seconds,
resident bytes and voluntary context switches summed across live threads.
Switches are a wakeup proxy. This kernel does not expose scheduler wakeup
counts. Short-lived processes and exiting threads can be missed. RSS sums
can double count shared pages. Group peaks use simultaneous observations.
The summary reports the final sample separately. Browser descendants are
counted in Chromium, outside the application. The observer is excluded.

## Busy replay

A second fresh home contains three empty saved chats and a one-time
scheduled run due five seconds after fixture creation. Startup discovers
the queue without a Codeberg tab. Two direct local API requests begin
1.2 seconds before the due time. The demo provider injects 5 ms per delay
unit. Sample every 250 ms and stop when both responses and the queue
settle. Require three completed journals with exactly one scheduled
request, and the due instant within the two interactive runs. Lateness
is journal creation time minus the scheduled timestamp, in milliseconds.

The interactive runs overlapped by 5,558 ms. Admission was 4,560 ms late.
The first smoke check expected all three executions to overlap. The current
write gate defers the scheduler while response writes are active. The
corrected test checks the due instant and reports actual admission delay.
The first browser experiment also reported both tabs as visible with
Playwright defaults. The isolated Chromium connection fixed that issue.
Node can appear as MainThread, so labels use the executable.

Focused tests and smoke replay passed. No production changes or speed
claims. Revert the instrumentation commit to remove the journey. Revisit
worker readiness and idle exit when R4 introduces supervised execution.
