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
