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
