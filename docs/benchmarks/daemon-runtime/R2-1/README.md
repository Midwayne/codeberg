# Sidebar read contract

Use the Linux release stack with the default Node listener and a
matching private worker. Each storage format has its own disposable
home and project. The SQLite case converts the original JSON offline.

```sh
python -m scripts.perf.runtime_rows "$LAUNCHER" --root "$RELEASE_ROOT" > "$ACTUAL"
diff -u backend/tests/fixtures/sidebar-rows.json "$ACTUAL"
```

The first read, warm read and restart returned the same five rows
from both stores. The JSON home includes an unreadable record, stale
and malformed metadata and missing summaries. Tied timestamps sorted
by file name or SQLite id. The fixture checks user turn counts including
an empty branch, Unicode titles, parent id, strict unread comparison,
pinned state and archive state. No application code changes here.

## JSON comparison

Run `cargo test --locked --release --all-features --test sidebar` on
Unix. The Rust reader opens entries relative to the store without following
links. It accepts metadata with a matching inode, size, nanosecond mtime
and chat id. A miss streams the transcript one message at a time without
materializing message parts. This comparison never rewrites the sidecar.

The three tests cover the captured response, identity changes, mixed
stores and filename ties. A prefix such as `a-` sorts before `a` when
the filenames include the extension. SQLite orders the bare ids.
No browser route selects this reader yet. Timing and peak RSS remain open.

## SQLite comparison

The worker and comparison use the same ordered query. The comparison
opens the existing database read-only, rejects mixed directories and
links, and projects only the public sidebar fields.

```sh
cargo build --release --locked --all-features --example sidebar_compare
python -m scripts.perf.runtime_rows "$LAUNCHER" --root "$RELEASE_ROOT" \
  --reader "${CARGO_TARGET_DIR:-target}/release/examples/sidebar_compare"
CODEBERG_AGENT_WORKER="$RELEASE_ROOT/target/release/codeberg-d" \
  npm test --prefix agent -- src/web/sessions/native.test.ts
```

The example matched the original captured rows for both stores before
launch and after shutdown. All five native worker tests passed. A
separate SQL test checks prefix ties, missing databases and absence of
message-table dependencies. SQLite may manage its normal WAL side files.
This comparison does not route browser requests.

## Unchanged launch noise

Both sides use the same release stack at `6d181293` with the opt-in
Rust listener and Node handling lists. Use the instrumented harness
from R2-1d1 and a launcher wrapper exporting `CODEBERG_WEB_RUNTIME=rust`.
Linux 6.18.64 x86-64, AMD EPYC 9V74, two CPUs of quota and 8 GiB,
Go 1.27.4, Rust 1.101.0 (release, all features), Node 24.22.3,
Chromium 156.0.8078.79 and Python 3.12.14. No cache eviction or
browser throttling. Each side gets a fresh deterministic fixture
of 90 chats × 51 inputs. Warm measures the second JSON launch after
one open. SQLite conversion runs before timing.

```sh
B_ROOT="$RELEASE_ROOT"
for storage in json sqlite warm; do
  python -m scripts.perf.runtime_bench --journey history --peak-rss \
    --a "$PROXY_LAUNCHER" "$RELEASE_ROOT" --b "$PROXY_LAUNCHER" "$B_ROOT" \
    --scenario "$storage" --out "$OUT/$storage"
done
```

The sampler sums RSS across the launcher and live descendants every
20 ms through open. This includes Node, daemon and helpers, excludes
the separately launched browser, can count shared pages twice and can
miss short peaks. Each cell gives the median and maximum absolute
paired difference in five alternating pairs.

| Fixture | First row (ms) | Open (ms) | Peak RSS (bytes) |
|---|---:|---:|---:|
| [First JSON](noise/json/) | 119.26 / 224.23 | 144.60 / 308.98 | 761856 / 6701056 |
| [SQLite](noise/sqlite/) | 25.66 / 295.04 | 49.89 / 457.74 | 1081344 / 1794048 |
| [Repeat JSON](noise/warm/) | 54.83 / 167.57 | 71.73 / 225.37 | 1396736 / 9240576 |

All 30 measured opens passed the project header, visible title, first id,
row count, selected chat and message count assertions. No speed claim.

For R2-1d2 test whether replacing the unfiltered list behind Node's
existing admission checks reduces first-row latency. Compare with a TS
variant that skips sidecar refresh on a miss. Require a median paired
saving above the unchanged maximum for that fixture and no open or RSS
regression beyond the corresponding median absolute difference. Treat
smaller gains as inconclusive. No rollout without separate first-answer,
search, idle, queue, recovery and project checks under the plan.

## Isolated list comparison

Parent `b6c62b05`, same release flags, host, deterministic inputs,
launcher and checks as [unchanged launches](#unchanged-launch-noise).
A uses the unchanged stack. Each B is a separate disposable copy
of that revision. Apply **one** patch inside each copy and rebuild
the agent there. Keep the same UI and daemon binaries. Use only
synthetic stores. The patches are experiment inputs, never installed.

```sh
git apply --unidiff-zero "docs/benchmarks/daemon-runtime/R2-1/$VARIANT.patch"
npm run build --prefix agent
python -m scripts.perf.runtime_rows "$PROXY_LAUNCHER" --root "$B_ROOT" > "$ACTUAL"
python -c 'import json,sys; assert json.load(open(sys.argv[1])) == json.load(open(sys.argv[2]))' \
  backend/tests/fixtures/sidebar-rows.json "$ACTUAL"
```

Repeat the history loop above with B_ROOT set to that copy and a
fresh OUT. The [rust patch](rust.patch) invokes the release example
from R2-1c for each unfiltered list, including the one used during
recovery. Build it under the copy's target directory. This includes
process startup, serialization and parsing overhead. It cannot
estimate a future in-process daemon route. The [ts patch](ts.patch)
removes the atomic sidecar refresh on JSON cache misses, keeping
in-memory metadata. SQLite already delegates to its worker and does
not use that code, so skip SQLite for this variant. Warm measures
a second launch of the same variant, including the effects of any
sidecars it chose to write on the first.

The initial textual Rust diff failed because object keys were sorted.
Parsed values and row order matched the five-row capture for both
variants on both stores, including warm reads and restarts.

Each cell shows the A and B medians, then the median of paired
B minus A differences. The latter can differ from subtracting
the medians. Linked summaries include absolute spread and raw trials.

| Variant | First row (ms) | Open (ms) | Peak RSS (bytes) |
|---|---:|---:|---:|
| [rust json](rust/json/) | 2634.58 → 2663.38 (+210.52) | 2975.79 → 2993.44 (+189.32) | 122232832 → 122544128 (+311296) |
| [rust sqlite](rust/sqlite/) | 1629.66 → 1582.59 (-47.07) | 1955.86 → 1892.49 (-82.24) | 132182016 → 131756032 (-167936) |
| [rust warm](rust/warm/) | 1790.9 → 1786.05 (-4.85) | 2162.99 → 2177.73 (-126.53) | 121831424 → 122593280 (+180224) |
| [ts json](ts/json/) | 2106.49 → 1737.66 (-310.37) | 2335.99 → 2059.26 (-351.19) | 122597376 → 122777600 (+188416) |
| [ts warm](ts/warm/) | 2042.97 → 2454.31 (+39.46) | 2519.28 → 2866.91 (+43.86) | 126164992 → 121536512 (-3993600) |

All 50 measured opens passed. Rust missed the first-row threshold
on every fixture and exceeded the first JSON open regression budget
(+189.32 ms versus 144.60 ms). The largest JSON first-row difference
was 1346.94 ms, with handoff alone differing by about 570 ms in that
pair. Do not attribute the full difference to the reader. Skipping
the TS refresh cleared the first JSON threshold but lost that benefit
on restart. Neither experiment restores missing sidecars reliably.

Run `npm test --prefix agent -- src/web/sessions/meta.test.ts` in
each copy. For the Rust source test, link the disposable copy's
`agent/src/target` to its release target so the module-relative CLI
resolves outside the bundle. The unchanged version passed 3/3.
Both experiments failed the stale summary rebuild test with a missing
sidecar. The Rust variant also bypassed the Node read concurrency
spy, so this test cannot establish Rust concurrency. Retain the
current reader. A future comparison could measure bounded refresh
after recovery while keeping metadata version and cleanup guarantees.

## Recovery gate

At `91f03632` a synthetic chat with one saved question has a running
legacy journal containing two. A second project has the same chat id
and no messages. Test both JSON and an offline SQLite conversion.

```sh
python -m scripts.perf.runtime_row_recovery "$PROXY_LAUNCHER" \
  --root "$RELEASE_ROOT" --reader "$RELEASE_ROOT/target/release/examples/sidebar_compare"
```

The direct reader before startup returned one turn in both stores.
The first browser API list returned two, and the journal was marked
interrupted. The direct reader after shutdown matched that response.
A second launch preserved the full row. The other project stayed empty
of messages and an unknown project returned 404. All six cases passed
across the unchanged stack and both disposable builds above. Moving
the synthetic JSON journal aside before launch made the first-list
assertion fail as expected.

Keep the current Node list path. Its run manager calls the list itself
to discover snapshots that need replay. Serving the direct read before
that work would expose stale history. Revisit after R2-5 establishes
a recovery barrier per project and after the sidecar and timing gates
pass. No rollout, data conversion or rollback action for users.
