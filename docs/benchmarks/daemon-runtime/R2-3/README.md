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

## Cleanup during writes

Parent `24956a31`. Run the ordinary release launcher with disposable
projects, a demo provider and a 500 ms delay between model chunks.

```sh
python -m scripts.perf.runtime_session_cleanup "$LAUNCHER" --root "$RELEASE_ROOT"
```

A cleanup request must return 409 during a stream and after disconnect
while the run still owns the chat. Deleting the active chat must also
return 409. After stopping the run, send a cleanup request with its
final byte held back. An empty patch changes from 400 to 409 when the
gate is reserved. A competing cleanup and pin update must then fail
with 409. A pin in another project remains writable. After the final
byte, verify the reported ids and bytes, the retained pinned and recent
chats, a subsequent successful edit and the records after restart.

The initial parity check expected one old unpinned chat to be removed
from either store. It failed on SQLite. The cleanup catalog enumerates
JSON files only. Both listeners reported and removed one JSON chat
but correctly reported their current zero SQLite targets. The replay
now records those distinct behaviors and passed all four cases. This
is a **rollout difference**. Do not implicitly expand bulk deletion
when moving ownership. Decide SQLite preview and deletion semantics
together, with a user-visible change and recovery coverage. Individual
SQLite deletion was verified separately in the mutation replay.

The in-app storage guide documents the SQLite limitation. Chromium
opened the updated guide without a project or chat model configured.
Agent checks passed with 2256 tests and 23 skips and the existing
bundle size warning. The 14 harness tests passed.

## Failed JSON removal

Parent `4f8d035f`. A refused primary unlink must fail the request
and preserve the chat, journal and spilled content. On both listeners
the parent returned 204 and removed the attachment while leaving
the JSON record in place. The store regression also resolved instead
of rejecting. The TypeScript writer now propagates the failure before
invalidating metadata or removing related files. A missing record
still allows a retry. Closing active browser sessions happens first
and is not reversed. Ancillary file cleanup remains best effort.

Build the agent and release stack, then run the following with the
direct launcher. For the Rust listener repeat `refused_delete` with
a launcher wrapper that sets `CODEBERG_WEB_RUNTIME=rust`.

```sh
make agent-check
python -m scripts.perf.runtime_faults "$LAUNCHER" --root "$RELEASE_ROOT"
```

Only the disposable fixture's seed file receives EACCES. Require one
failed attempt, HTTP 500, the full saved record and original attachment
bytes after restart, then 204, 404 on read and no attachment after retry.

Both listeners passed. The direct fault suite also recovered all 76
stream events and reopened SQLite after worker exit. Agent checks
passed (2257 tests, 23 skips, existing bundle warning), as did 29
focused tests with the worker, 14 harness tests and the Chromium guide
check before project or model setup. No routing or format change.

## Failed replacements and stale revisions

Parent `a63c8305`. A rejected replacement must leave the original
three messages intact, and a later successful retry must survive
restart. Use the release stack above with Python SQLite supporting
FTS5 and the trigram tokenizer.

```sh
python -m scripts.perf.runtime_session_failures "$LAUNCHER" --root "$RELEASE_ROOT"
```

The negative control without the SQLite trigger returned 200 instead
of the required 500. In a disposable offline database the trigger
aborts a replacement insert after the header update and message
deletions. On JSON, the fixture injects ENOSPC at temporary file open.
Neither case fills a real disk. Require the specific error, unchanged
HTTP response on read, and identical JSON bytes or SQLite header,
revision, messages, digests and FTS rows after shutdown.

Restart, retry with new content and shut down. On SQLite submit both
delete and save with the original revision through the packaged worker.
Require two conflicts and unchanged persisted state. Reopen with Node
and verify the complete acknowledged chat. Both stores passed behind
both listeners (12 launches). The ordered worker replay and 14 harness
tests passed. No production code, performance claim or routing change.

## Interrupted deletion

Parent `d6a36627`. A surviving journal must never recreate a deleted
chat. Use the same release stack, with only temporary fixture homes.

```sh
python -m scripts.perf.runtime_delete_recovery "$LAUNCHER" --root "$RELEASE_ROOT"
```

First recover the legacy interrupted journal and create a neighboring
chat. The preload exits the disposable agent when removal of that
specific journal directory begins, after deleting the primary record.
The initial control without a hook failed the observation check. A
simulated EINTR alone was swallowed by best-effort cleanup and returned
204. With process exit, the connection closed on Node and the proxy
returned 503 (the initial expectation of 502 was wrong). Require one
observed interruption and the journal on disk. This simulates process
loss, without testing power failure or directory sync.

On Node restart, the deleted id stayed absent from list and load.
Retry returned 204 and cleared the journal. A second restart verified
the sibling and the same id in another project were unchanged. Both
stores and listeners passed. The direct fault suite and 14 harness
tests passed. No ownership change. Measure existing writers before
considering JSON and SQLite independently.

## Unchanged edit timing

Parent `8a9aed58`. Use the current release stack on both sides and
the pre-migration application from the concurrency replay for rollback.

```sh
python -m scripts.perf.runtime_edit_pairs \
  --parent "$LAUNCHER" "$RELEASE_ROOT" \
  --candidate "$LAUNCHER" "$RELEASE_ROOT" \
  --rollback "$PREVIOUS_LAUNCHER" "$PREVIOUS_ROOT"
```

Alternate five pairs per store on fresh homes with 90 chats × 51
messages. Load the sidebar through the Rust listener. Sum five
sequential loopback HTTP durations through response body read. Rename,
pin, archive, save 52 messages with a derived title and delete a
different chat. Exclude setup, verification and rollback. Compare the
saved record and all 89 sidebar rows again after reopening with the
previous stack. Omitting the pin failed validation. Each sample sent
5033 and received 44 HTTP body bytes. These exclude headers, internal
IPC, browser work and indexing pressure.

The [first run](edits/initial.jsonl) passed but a separate fixture
overlapped the SQLite series. Its largest absolute paired differences
were 58.85 ms JSON and 297.83 ms SQLite. Use the [separate repeat](edits/repeat.jsonl)
below for the initial screen. Values in ms, differences parent minus
candidate. Both labels run identical code.

| Store | Operation | Parent median | Candidate median | Paired min | Paired median | Paired max |
|---|---|---:|---:|---:|---:|---:|
| json | rename | 8.83 | 17.36 | -10.29 | -6.73 | 2.16 |
| json | pin | 6.88 | 8.59 | -10.01 | 0.04 | 2.02 |
| json | archive | 7.63 | 7.37 | -6.00 | 1.12 | 1.28 |
| json | replace | 60.60 | 81.76 | -105.08 | -21.16 | 12.39 |
| json | delete | 4.27 | 4.92 | -3.53 | -1.28 | 2.01 |
| json | total | 94.93 | 119.06 | -126.80 | -37.38 | 19.86 |
| sqlite | rename | 9.85 | 11.73 | -6.38 | -1.56 | 10.45 |
| sqlite | pin | 4.97 | 5.62 | -2.61 | -1.47 | 0.41 |
| sqlite | archive | 4.03 | 4.79 | -6.58 | 0.28 | 2.45 |
| sqlite | replace | 57.42 | 59.48 | -31.00 | 2.97 | 8.86 |
| sqlite | delete | 6.13 | 8.41 | -9.85 | -0.45 | 5.55 |
| sqlite | total | 89.19 | 91.60 | -55.74 | 2.15 | 16.04 |

All 40 sequences and previous-stack reopens passed across the two
runs, along with 14 harness tests. On this host a five-pair total
median gain would need to exceed 126.80 ms for JSON or 55.74 ms for
SQLite to clear the repeat's largest absolute differences. The JSON
threshold exceeds its own parent median. Use longer repeated workloads
before judging smaller changes. No speedup claimed, no default change.

## JSON writer gate

Parent `65b6f58a`. Keep JSON mutations, journal recovery and deletion
under one project gate and per-chat queue. Run with the release stack.

```sh
python -m scripts.perf.runtime_json_owner "$LAUNCHER" --root "$RELEASE_ROOT"
```

A rename is the first request against a stale snapshot. Observe
recovery and rename before holding the next pin immediately before
atomic publication. Queue an archive, require cleanup to return 409 and
allow a pin on the same id in another project. Release the hold, check
both flags and all recovered messages, then remove an old chat through
cleanup and the recovered chat individually. Check the other project
and absence of both deleted chats after restart.

Without a hold the cleanup control returned 200. In an isolated copy of
the bundle, replacing the prior write lookup in `serial` with an already
resolved promise let the second writer reach publication during the hold.
The replay caught it. Both unmodified listeners passed and 14 harness
tests passed. One Node pid handled all observed publications and
removals per launch. This trace covers fixture paths, not a system-wide
lock or a proof against uninstrumented writers.

**Decision.** Keep forwarding. The Rust listener has no equivalent of
the project write gate or the queue shared with run recovery. Moving
only a PATCH or DELETE would bypass both. Revisit after R2-4 and R2-5
with one owner for the full store, the R2-3a–c checks, edit measurements
and rollback. No production or timing change.

## SQLite writer gate

Parent `9ce2a740`. Recover the legacy journal before the first rename.
On the disposable converted database reserve the writer using
`BEGIN IMMEDIATE` without editing rows. The unlocked control returned
200 instead of the expected error.

```sh
python -m scripts.perf.runtime_sqlite_owner "$LAUNCHER" --root "$RELEASE_ROOT"
```

While a pin waits for the worker transaction, another project can
commit and cleanup must return 409. The initial direct and proxy waits
were 5.019 and 5.023 seconds. After sharing the fixture runner, both
again returned 500 with the lock error at 5.020 and 5.055 seconds.
This is consistent with one five-second busy timeout. No revision
changed until the explicit retry. Cleanup released, all recovered turns
and flags matched the offline export and both projects reopened intact.

**Decision.** Retain the SQLite worker behind the existing Node gate.
A revision check protects the row, but cannot reserve a project during
recovery or cleanup. The R2-3b bulk scope and R2-3a2 tagged-reader
limitation remain. Transfer requires shared admission and recovery
(R2-4 and R2-5), full store replay, parent timing and verified rollback.
No performance claim. The JSON gate, failed saves, interrupted deletion
and 14 harness tests are regression checks for the shared runner.
