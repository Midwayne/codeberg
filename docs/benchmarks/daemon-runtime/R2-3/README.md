# Session mutation and cleanup gates

## Concurrent browser edits

Parent `a1169652`. Build the Linux release stack as for the
[sidebar replay](../R2-1/README.md#unchanged-launch-noise). Use the
ordinary launcher. This probe selects the listener in each separate
temporary home. Build the [R0-2a application](../R0-2a/unchanged/README.md)
at `26c453a7` for the optional previous-stack check. Its backend, launcher
and agent sources match `cf2409b0`.

```sh
python -m scripts.perf.runtime_session_mutations "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_session_mutations "$LAUNCHER" --root "$RELEASE_ROOT" \
  --rollback "$PREVIOUS_LAUNCHER" "$PREVIOUS_ROOT"
```

Five HTTP clients start together against the same id. They save a
derived title and messages, rename, pin the chat, archive and mark it
read, and pin a retained message. Each response and the combined
record must agree. A negative control that dropped the manual rename
while simulating success failed the saved-record check. Invalid
mixed-field updates and missing parents were rejected. A branch was
created and deleted. The parent and a second project's independent
chat stayed intact. The full records and sidebar must survive restart
on the direct listener without resurrecting the deleted branch.

All four storage and listener combinations passed on each restart
target. Fourteen harness tests passed. The overlap is at HTTP
submission, not a guarantee of every possible disk ordering. This
checks manual title precedence over browser saves. Generated titles,
stale revisions, stream admission and storage failures need separate
checks. The pre-migration application supports both stores. The
published v2.1.0 tag predates SQLite support and requires a separate
JSON compatibility check.
