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
