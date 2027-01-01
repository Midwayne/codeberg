# Run admission and journal checks

## Concurrent admission

Parent `e5336ae2`. Build the release stack as for the
[session checks](../R2-3/README.md). Use the normal launcher and
isolated demo homes. No provider credentials are needed.

```sh
python -m scripts.perf.runtime_admission "$LAUNCHER" --root "$RELEASE_ROOT"
```

Two clients submit the same request together. Require the same running
id. Pause the scripted grep before dispatch, disconnect one subscriber,
and reject both a changed body under the original id and a second
request id during the active search. Release the call and collect all
events from the remaining subscriber. Repeat the identical request
and compare the stream and cursor after tool input before and after a
direct-listener restart. Verify one journal, one matching tool start
and completion, identical outcomes and exactly one grep dispatch.

The control expecting conflict for an identical retry received 200.
The general trace also saw two tool endpoint calls, so the fixture
counts only grep by name and records no arguments. JSON and SQLite
passed on both listeners twice. The original browser and worker
contracts and 14 harness tests passed. This checks one read-only
demo tool and a subscriber disconnect. Process death and durability
need independent probes. No production route or timing change.

## Shared message integrity

Parent `3a0852f9`. Only load a referenced history message when its
stored bytes match the recorded digest. Keep inline history readable.
The original reader accepted substituted JSON, attempted to open a
malformed reference and returned empty history for a null reference
list. The first malformed reference test used the word “invalid” as
a filename and matched the filesystem error. Using “short” instead
made the test fail as intended.

```sh
CODEBERG_AGENT_WORKER="$RELEASE_ROOT/target/release/codeberg-d" \
  npm test --prefix agent -- src/web/runs
make agent-check
python -m scripts.perf.runtime_history_integrity "$LAUNCHER" --root "$RELEASE_ROOT"
```

The parent returned 200 for a substituted message. The corrected
reader shares digest validation with tool payloads and checks raw
bytes before parsing JSON. The packaged replay initially expected
500, but project initialization reports 503. On both listeners and
stores a different project remained usable. Restoring the original
bytes offline allowed recovery after restart. The check runs when
history is loaded, not as a scan of every journal. Checksums detect
damage and do not authenticate a changed reference and file together.
No storage format or ownership change. Reverting removes this check.

All 86 focused run tests passed with the worker enabled. Agent checks
passed with 2260 tests, 23 skips and the existing bundle size warning.
Both packaged matrices (integrity and admission), 14 harness tests and
the Chromium storage guide check before project or model setup passed.

## Process exit around sync

Parent `8cb9c4c7`. Use the release stack and local demo provider.

```sh
python -m scripts.perf.runtime_run_exit "$LAUNCHER" --root "$RELEASE_ROOT"
```

The control without an exit hook failed the interruption check.
The disposable agent exits just before or after syncing the batch
containing the completed grep observation, or immediately after the
completed run checkpoint is renamed into place. Compare every event
received by the HTTP client with the on-disk prefix before reopening.
Restart on Node, verify the recovered question and answer id, then
retry the request and reconnect from the exact client cursor. Require
one grep dispatch, its recorded start and completion, and no missing
or duplicated prefix events.

All 12 combinations of interruption point, listener and store passed.
Each sync case delivered 16 events before disconnect and recovered as
interrupted. Each checkpoint case delivered 99 and reopened completed.
The 14 harness tests passed. The OS stays running and can retain
unsynced writes. This exercises process loss only. Uncertain tool
outcomes and torn final records still require separate checks.

## External results and torn lines

Parent `28fc7103`. A cursor counts published chunks, regardless of tool
entries or an incomplete final line. Use the release stack.

```sh
python -m scripts.perf.runtime_run_payload "$LAUNCHER" --root "$RELEASE_ROOT"
```

The empty control failed with no tool observations. Store the same
Unicode result twice through the worker. Require matching SHA-256
digests and a single byte-identical file. Interleave the tool records
with text chunks, ending halfway through a multibyte character on the
next line. Substitute valid but different JSON for the payload. Both
the worker and project recovery must reject it. Only the incomplete
line may be truncated.

After offline repair, require one text closure and one interruption
event, the original tool result, matching cursor suffixes through the
end and 400 for negative, fractional and out-of-range cursors.
A second restart must leave the journal unchanged. All four listener
and store cases passed, as did 14 harness tests. This fixture exercises
existing behavior without moving a reader or writer.

## Settled cursor comparison

Parent `a9ce6b96`. The Rust comparison reads only isolated, settled
snapshot directories. No listener dispatch, subscription, recovery or
write path changes. Build the example under the same target root as
the release daemon.

```sh
make check
cargo build --locked --release --all-features --example run_compare
python -m scripts.perf.runtime_cursor_compare "$LAUNCHER" --root "$RELEASE_ROOT"
```

Open the fixture from its session directory with descriptor-relative,
no-follow file opens. Check the run and chat identifiers and terminal
status. Refuse missing journals, running records, unknown row kinds,
incomplete lines and out-of-range cursors. Keep chunks as raw JSON to
avoid rounding provider numbers. The first test run lacked the module.
A follow-up negative case exposed a checkpoint that parsed successfully
when truncated at the reader limit. Reject files above 32 MiB before
parsing either file. This conservative comparison also declines a run
with no events file, even if the live owner could supply an empty stream.

On R2-4d copies compare the pending snapshot before recovery, then all
six legal cursor positions and the first invalid one after shutdown.
Check file contents before and after each phase. The example skips tool
rows when counting chunks. A substituted output still passed that
initial reader, including at the end cursor. Keep it offline pending
R2-4e2, which must verify the referenced content before any replay.

All four store and listener cases passed. Rust formatting and Clippy
passed, 152 tests passed and one macOS CoreML test was ignored.
All 14 harness tests passed. No performance claim.

## Referenced output verification

Parent `4c517335`. Repeat the settled cursor commands above. The
parent accepted a changed external result even with a cursor beyond
the last tool observation. Three Rust tests failed before the fix.

The offline reader now verifies each referenced file before returning
any chunks. It rejects damaged bytes, invalid JSON, malformed or missing
references and symlinks. The 32 MiB comparison budget counts the
physical event log plus every referenced payload's size, including
repeated references. This is stricter near the limit than Node's logical
size calculation. Rejecting a comparison leaves ownership unchanged.

The packaged probe also runs an actual demo search and compares the
complete response, positions around tool output and the end cursor
after stopping the application. It changes a result on the recovered
fixture and requires refusal at both the beginning and end of the run.

Both listeners and stores passed, including the original changed-output
control. Rust formatting and Clippy passed. The suite passed 155 tests
with one macOS CoreML skip and all 14 harness tests passed. No routing
change or speed claim.

## Settled retry identity

Parent `d0aa0a12`. Compare the stored request id and fingerprint
before history reconstruction. The first Rust test lacked the reader.
An explicit string slice type fixed a test closure borrowing a
temporary. Run the following with the release stack.

```sh
make check
cargo build --locked --release --all-features --example retry_compare --example run_compare
python -m scripts.perf.runtime_retry_compare "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_cursor_compare "$LAUNCHER" --root "$RELEASE_ROOT"
```

Submit a full request with Unicode text and a compact follow-up with
ordered history ids. Retry both after the second answer. Require the
original event streams and run ids. Change the first message, change
the trigger, then change the compact history ids. Require three 409s.
After shutdown, give the Rust example the same JS-serialized arrays
over stdin, including the null trigger slot. Require identical decisions
and unchanged store bytes. A missing, mismatched or active checkpoint
cannot decide a retry. The comparison assumes the agent's serialization
and an isolated snapshot. It cannot authorize new work, decide current
liveness or replace project admission.

All 20 decisions matched across four store and listener combinations.
All four cursor regression cases, 14 harness tests, Rust formatting,
Clippy and 157 Rust tests passed. One macOS CoreML test was skipped.
No runtime or performance change.

## Admission ownership and rollback

Parent `55590eed`. Add a fourth interruption point to the process
exit replay. Stop after grep returns but before its completed entry
is written. This is an uncertain outcome for the recovering process.
Require a start without an invented result, a preserved client prefix
and no additional grep call when retrying the same request.

```sh
python -m scripts.perf.runtime_run_exit "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_run_exit "$LAUNCHER" --root "$RELEASE_ROOT" \
  --rollback "$PREVIOUS_LAUNCHER" "$PREVIOUS_ROOT"
```

Use the [pre-migration application](../R2-3/README.md#concurrent-browser-edits)
for the second command. The missing hook control failed without an exit
marker. Release the first owner before starting either recovery target.
The previous application reopened both stores behind the direct listener
after all four exit points on both original listeners. The result covers
the pre-migration application with SQLite support, not the JSON-only tag.

**Decision.** Keep admission, append, terminal checkpoints and subscriptions
together on Node. The Rust comparisons can inspect settled copies. They
cannot own an active subscription or coordinate a browser request with
a due job during recovery. Moving only retry routing could miss the
in-memory admission queue. The [timing results](timing/README.md) also
show no demonstrated first-answer gain. Revisit with project recovery
in R2-5 before enabling an additional owner.

Both recovery targets passed all 16 cases each. The 14 harness tests
passed. No changes to production execution or admission.
