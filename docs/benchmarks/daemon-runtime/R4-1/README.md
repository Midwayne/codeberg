# Private execution prototype

## Execution frames

R4-1a · Parent `e009f674` runs turns in the web process. Keep that path
unchanged. Test whether a single TypeScript reader can bound unfinished
input and isolate cancellation across turns without a request queue.
Any oversized frame accepted, overlapping lease or cross-turn cancellation
fails this contract. No startup, CPU, memory or latency win is claimed.

Each pipe carries one UTF-8 JSON object per line, at most 65,536 bytes
excluding LF, in either direction. All frames require numeric version 1.
Bad UTF-8, malformed commands and incomplete final lines fail the reader.
Extra fields are discarded. A start requires a string prompt and a positive
safe integer ID greater than every previously admitted ID on this pipe.

```json
{"version":1,"op":"start","id":1,"prompt":"plain"}
{"version":1,"op":"cancel","id":1}
```

After `ready`, an admitted start may emit `event` frames with `data`, then
one `end` with status `completed`, `failed` or `cancelled` on a healthy pipe.
Turn replies echo the ID. A refused start gets `rejected` with code
`busy`, `stale_id` or `closed`. Busy IDs can be retried after cleanup.
Cancellation has no separate acknowledgment and only signals the matching
active turn. Close aborts work and blocks future admissions.

Run `cd agent && npm test -- src/execution`. The missing modules initially
failed collection. All 11 cases passed after implementation, including
fragmented multibyte input and repeated release. Typechecking caught
`Array.fromAsync` outside the configured target. Async iteration passed
the retry. This in-memory replay excludes pipe copies and process costs.
Revert the checkpoint to drop the codec and slot. No migration is needed.

Full check on Node 24.22.3: `make agent-check` passed with 2,273 tests
passing and 23 skipped. Vite warned about large chunks.

## Demo child

R4-1b · Parent `385751a7` had no execution entry, so resolving the bundle
failed before the build change. Verify that a single demo child can handle
sequential requests and cancellation over real pipes. The launcher never
starts it. Existing Node startup, CLI and browser routes remain unchanged.

Run on Linux with Node 24, Python 3 and psutil from the repository root.

```sh
make agent-check
python -m scripts.perf.runtime_execution agent/dist/execution.js
```

Each run uses an empty temporary home and working directory, a minimal
environment and five fresh Node processes. Only `CODEBERG_DEMO_AGENT=1`
enables the entry. The first process streams scripted model events, proposes
a grep call without executing it, rejects overlap and stale IDs, recovers
after a simulated error and cancels active work on EOF. The others check
missing opt-in, disconnected output, malformed input and a 65,537-byte
unfinished frame. Each must exit silently with status 1. The replay checks
for child processes and network sockets during and after turns. These
snapshots cannot rule out transient connections.

Three consecutive isolated runs passed. The isolated lint copy initially
lacked the ESLint config and local rules. Restoring both allowed lint to
run. The four pre-existing JS outputs matched the parent byte for byte.
The added bundle is 18,493 bytes. The deadlines protect
the test from hangs, with no latency or resource gain inferred. Revert the
entry, demo adapter and replay to return to the protocol-only build.

The repository build passed `make agent-check` with 2,273 tests passing,
23 skipped and a Vite chunk size warning. The rebuilt child passed the
same replay and all four existing JavaScript checksums matched again.
