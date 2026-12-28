# Saved chat read contracts

## Browser pages

Parent `97abb6cc`. Use the same Linux stack and proxy wrapper as
[the sidebar replay](../R2-1/README.md#unchanged-launch-noise).
Each invocation creates separate synthetic JSON and offline-converted
SQLite homes. The second project uses the same chat id with no messages.

```sh
python -m scripts.perf.runtime_pages "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_pages "$PROXY_LAUNCHER" --root "$RELEASE_ROOT"
```

All four combinations returned the expected full objects. Each check
compares the response to an independent slice of the original 403-message
record, including a Unicode title, pin, parent and nested custom part.
A limit without offset still returns the full record. The default page
has 100 messages, a requested 999 caps at 400, and offset 400 returns
the last three. End and maximum safe offsets return empty arrays.
Negative, fractional and unsafe offsets, zero limit and invalid limit
returned 400. A missing chat returned 404. The other project returned
its independent empty record. A negative control expecting 401 messages
for limit 999 failed as intended.

This captures response parity only. The JSON agent still parses the
whole record. R2-2b will check whether a streaming reader can retain
only the selected messages while preserving metadata and rejecting
damaged or misdirected records. No listener switch or speed claim.
