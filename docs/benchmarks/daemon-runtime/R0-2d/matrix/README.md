# R0-2d · Saved history fixtures

[Raw paired smoke checks](samples.jsonl) · [Plan](../../../../daemon-runtime-plan.md)

**Question.** Can the same launcher-to-browser check detect a wrong chat,
a skipped legacy migration or an unusable empty state across storage and
scale variants? This is a correctness exercise on two unchanged builds.
Each case used one pair. Several cases ran concurrently with other checks.
Do not use these timings for performance decisions.

## Replay

Use the [launch prerequisites and build commands](../../R0-2a/unchanged/README.md).
Both builds have identical production sources to parent `a49a6e4a`, on the
same machine and toolchain as R0-2a. The SQLite case requires the matching
agent migration bundle. No provider calls or vector index are needed.

```sh
run_history_case() {
  python -m scripts.perf.runtime_bench --journey history --scenario "$1" \
    --a "$LAUNCHER_A" "$CHECKOUT_A" --b "$LAUNCHER_B" "$CHECKOUT_B" \
    --pairs 1 --chats "$2" --inputs "$3" --out "$OUTPUT/$1-$2-$3"
}

for scenario in empty legacy warm sqlite catalog attachment corrupt json evict
do
  run_history_case "$scenario" 3 5
done
run_history_case json 500 201
run_history_case json 1000 51
```

Each output directory must be new. The raw file here combines the sample
lines with their scenario, chat and input counts from the matching summary.
For comparisons use five pairs per fixture on a quiet host. Never aggregate
across cases. The 90 × 51 baseline is recorded separately in R0-2a.

| Scenario | State before launch and check |
|---|---|
| empty | No catalog or chats. Verify the catalog is empty, click Add project and wait for the dialog. |
| json | No summary sidecars. Verify project, count, first ID, title, message count and active selection. |
| legacy | Move only synthetic chats to the old home layout before startup. Require the correct migration marker, destination and removal of the old directory. |
| warm | Open once and shut down, then relaunch with the same files and fresh browser context. Record only the second startup. |
| sqlite | Convert the isolated JSON fixture offline with the real migration CLI. Check the active store remains SQLite-only. |
| catalog | Create 10,000 distinct project directories and IDs with the first selected. |
| attachment | Require byte-for-byte restoration of a 1 MiB encoded attachment from a content-addressed blob. |
| corrupt | Add a malformed sibling. Require the intact rows in the list and preserve the damaged file. |
| evict | Sync the synthetic chats and advise Linux to evict their cached pages. Advisory only. OS caches otherwise uncontrolled. |

The history path measures through opening the chat. It shares the launch
lifecycle and timing boundaries with R0-2a. Unit checks cover partial legacy
moves and catalog generation. No runtime behavior changes. Revert this
checkpoint to remove the scenarios. Failure injection follows separately.
