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
