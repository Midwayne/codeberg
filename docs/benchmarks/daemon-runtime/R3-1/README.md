# Resource monitoring and usage

## Collector handoff

Parent `adb25126`. A failed registration with a replacement daemon should
select the local worker until the next successful probe. A delayed failure
from an earlier registration must not start another worker.

```sh
make agent-check
python -m scripts.perf.runtime_collector "$LAUNCHER" --root "$RELEASE_ROOT"
```

Use the [release setup](../R0-2a/unchanged/README.md). In a disposable
home, the Node preload changes the reported PID on the first daemon
snapshot and rejects only the second registration. The daemon and local
worker are real. The parent started a worker but continued returning daemon
samples. The packaged test timed out waiting for a worker ID. The unit
test also caught an empty worker response after the late read failure.
An initial test used an ES2024 promise helper. Replaced it with an ES2022
promise for the agent type check.

The client now tracks the registration that issued a read. Only a failure
of the current registration activates fallback. Retry a superseded read
once. Preserve the existing 30-second registration retry. The daemon's
own process-wide sampler may keep running during a client outage.
This does not prove a reduction in idle CPU or memory.

The first isolated test checkout lacked the launcher's backend marker.
With the release layout restored, both listeners returned a stable worker
ID during fallback and the original daemon collector ID after the real
30-second retry. Five focused monitor tests and 14 harness tests passed.
Revert the client, regression and guide together. No stored data changed.

`make agent-check` passed with 2,261 tests, 23 skips and Vite bundle
warnings. The tested web agent bundle matched the build byte for byte.
The new storage guidance rendered in Chromium before project or model setup.

## Shared usage reports

Parent `3b6e01be`. Establish which rows a read-only usage implementation
must include. Run against the release stack with a fresh synthetic home
per listener.

```sh
python -m scripts.perf.runtime_usage "$LAUNCHER" --root "$RELEASE_ROOT"
```

A control expecting an inclusive end date failed. The ledger spans leap
day and a UTC month change, with 28 in-range calls, two excluded records,
timestamp ties, missing prices and missing token counts. Each month ends
without a final newline. Read through one project, restart and select
another. Compare all report fields, check the ledger remains byte-identical
and verify CSV includes all pages with escaped project names.

Both listeners passed 28 combined report checks, four exports and twelve
invalid requests. All 14 harness tests passed. No data owner, accounting
rule or retention setting changed. The fixture does not exercise pending
writes, locale-sensitive model ordering or per-process write failures.

## Offline usage aggregation

Parent `68bf5430`. Compare the stopped ledger with the reports above,
including every breakdown, stable equal-time ordering, empty pages and
unreported versus unpriced counts. The process-local failed write count
has no on-disk equivalent and stays with Node.

```sh
make check
cargo build --release --locked --all-features --example usage_compare
python -m scripts.perf.runtime_usage_compare "$LAUNCHER" --root "$RELEASE_ROOT"
```

The example accepts a disposable usage directory, start and exclusive end
dates, activity and page. Use the release target directory for the example.
Each month is opened relative to a directory descriptor without following
links. Stop at its observed length and fail on truncation or broken JSON.
The first test failed without the reader. An end date in December 9999
also exposed an overflow when advancing past the final month. Stop at the
requested bound when no later date exists.

Both listeners matched all seven fixture reports apiece with unchanged
ledger contents. Formatting, Clippy, 164 Rust tests and 14 harness tests
passed. One macOS-only test was skipped.

Changing the second model from `beta` to `Beta` failed full equality.
On this host Node returned `alpha, Beta` and the Rust ordered map returned
`Beta, alpha`. The browser route remains on Node. Resolve locale ordering
before moving any reports. Keep the existing write serialization and health
counter. No timing claim. Revert the example, module and time dependency
together to remove the comparison.

## Model collation

Parent `f0a82329`. The seven-label fixture includes case differences,
accents and two spellings of the same accented letter. The original
comparison failed on page one. A stable sort must preserve the first
appearance of equivalent labels while keeping their totals separate.

Use the offline commands above. The example now takes a final locale
argument. The harness queries the Node default in the same isolated
environment and compares complete reports. It also compares the model
sequence with Node's Intl.Collator in English (US), Swedish, German and
Turkish. A preliminary build started before adding the insertion-ordered
map dependency failed to resolve it.

Inject the comparison function at report assembly. Only the example
uses ICU4X collation. Confirm with
`cargo tree --locked -p codeberg-d --edges normal -i icu_collator`.
This check does not establish parity for every locale or ICU version.
The live route still uses Node and is unchanged by this checkpoint.

All 14 reports and eight sequence checks matched, including Swedish
ordering of Å after the other labels. Rust formatting, Clippy, 164 tests
and 14 harness tests passed. One macOS-only test skipped. No performance
claim. Revert this change to restore the prior byte-order comparison.

## Daemon retention after clock changes

Parent `01ac3d72`. Feed timestamps of 10, 30, 40 and 20 seconds into the
real history without changing the system clock. The parent returned all
four readings after the backward jump. The retained history should contain
only 10 and 20 seconds. Otherwise a cursor reset can reintroduce readings
ahead of the current point.

```sh
cargo test --locked --release --all-features --lib api::resources::tests
make check
```

Keep the one-hour cutoff, 360-point bound and process sampling interval.
The existing rapid-refresh test and the new regression live in the resource
test module. No persistence or scheduling changes. Revert the retention
predicate to restore the prior behavior.

The failing test showed all four points before the fix. Formatting, Clippy
and 165 Rust tests passed with one macOS-only skip. The web build passed
with existing chunk warnings. Chromium rendered the updated storage guide
before project or model setup. No latency or memory claim.

## Fallback retention after clock changes

Parent `2ceecda4`. Emit 10, 30, 40 and 20 second samples from a test
worker, then request history after the previous 40 second cursor. On the
parent, the client correctly reset the cursor but returned readings from
the future. Retain only older samples inside the window, then append the
current one. Equal-time disk refreshes still replace the previous point.
Keep process details on the current sample and remove them from history.

```sh
npm test --prefix agent -- src/web/resource-monitor.test.ts
make agent-check
```

The fallback test failed on the old filter and all six transport tests
passed after the fix. No sampler, storage or interval change. Revert the
filter and guide together. Keep the daemon regression independent.

Agent checks passed with 2,262 tests, 23 skips and existing Vite warnings.
All 14 harness tests passed. Chromium verified the guide before setup.

## Shared appends and cleanup

Run the packaged demo with two disposable projects per listener. Hold the
first usage append before opening the monthly file. Start a report for
the other project. It should wait for the append and include the saved
call. Simulate a full disk on the second append only. The next chat must
still record usage. After removing an old chat, compare the entire report
and the number of exported rows. Restart and check that only the failure
counter resets.

```sh
python -m scripts.perf.runtime_usage_writes "$LAUNCHER" --root "$RELEASE_ROOT"
```

Disabling the injected error broke the three-call assertion. Each run
requires exactly three durable calls, one failed write and one old JSON
chat removed. Only the agent process can see its pending promise and
failure counter. Do not dispatch reads against a separate file reader
until serialization and health accounting are shared. This check uses
JSON chat cleanup. SQLite bulk cleanup remains outside the supported
scope. No data migration or speed claim.

Both listeners passed against `2743d1f8` with all 14 harness tests. The
200 ms observation checks for an early response. The count after release
also guards against returning stale data. The preload affects only the
disposable agent and never writes to a configured home.
