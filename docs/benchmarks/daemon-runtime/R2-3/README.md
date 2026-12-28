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

## Tagged reader rollback

Parent `f9cf9b56`. Bundle only the v2.1.0 JSON store using the
installed agent dependencies and esbuild. Run the script from a
checkout containing the tag commit. Use Linux, Node 24 and the
current release worker with the proxy launcher wrapper.

```sh
work=$(mktemp -d)
git archive a50529f2178d28b25fb7f1401c29db98f38177e6 agent/src | tar -x -C "$work"
ln -s "$PWD/agent/node_modules" "$work/agent/node_modules"
agent/node_modules/.bin/esbuild "$work/agent/src/web/sessions/store.ts" \
  --platform=node --format=esm --bundle --packages=external \
  --outfile="$work/agent/store.mjs"
python -m scripts.perf.runtime_session_rollback "$PROXY_LAUNCHER" \
  --root "$RELEASE_ROOT" --reader "$work/agent/store.mjs"
```

Direct JSON passed. The initial raw SQLite copy failed because the
tagged reader expects JSON. The final probe converts a copy with the
current offline migration command and opens the verified export. Both
copies matched the current saved record and sidebar. The deleted branch
stayed absent. Source file contents matched before and after. The
previous-stack replay passed again in all four combinations, along with
14 harness tests.

This exercises the tagged storage reader with current dependencies,
not the full historical launcher, UI, journal recovery or installer.
Never point the tagged application at an unexported SQLite store.
