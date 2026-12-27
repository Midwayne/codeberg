# R1-1 · Web listener experiment

The direct Node path on R0-4b is the control. The candidate will start the
same agent on a Unix socket in a launcher-owned private directory, with
Rust alone listening on the browser port. This lets subsequent routes move
individually. The extra hop has no expected speed advantage on its own.

Compare five alternating launch pairs on 90 JSON chats with 51 messages.
Record navigation response, first row, launch to streamed text and submit to
first text. Investigate a median paired regression greater than the observed
[unchanged-build noise](../R0-2a/unchanged/README.md) of 436 ms for the row,
450 ms from launch to text or 57 ms from submit to text. Treat any slower
HTML response as a reason to inspect readiness timing. Keep the direct path
as default regardless of the outcome. Before rollout, repeat search under load,
idle and scheduled job trials against the control. No sustained regression
outside measured noise is acceptable. One idle run cannot establish noise.

Reject cross-project reads, unintended writes, duplicate effects, early browser
handoff, lost stream events, concurrent port owners and lingering processes.
Repeat the [contract and startup replays](../../../../backend/docs/agent-worker.md)
on the assembled release. Disable the opt-in and restart on the same stores to
verify rollback. No data conversion is involved.

## Agent endpoint

The launcher can check `agent/dist/web.protocol.json` before starting either
listener. Require numeric `socket: 1` and verify `sha256` against the exact
`web.js` bytes. The digest detects mixed builds. It does not authenticate
untrusted software. Invoke the matching bundle with `--web-socket-v1 PATH`.
Use a new absolute path of at most 103 bytes in an owner-only directory.
Without that argument Node continues to bind the configured loopback port.

The [listener tests](../../../../agent/src/web/listener.test.ts) exercise
streaming with a browser Host and Origin, unsafe permissions and path limits.
A built-bundle smoke test checked the digest, opened a synthetic session
through the Unix socket with the TCP port unbound, then sent SIGTERM and
verified socket removal. The direct browser and worker replay also passed.

## Rust listener

The [proxy tests](../../../../backend/src/web/tests.rs) check that a stalled
browser applies backpressure during an 8 MiB transfer. Dropping a silent
stream closes the peer. Unsupported hosts, tunnels and attempts to override
project selection with a connection option fail before contacting Node.

With a release daemon and the R1-1a bundle, the browser contract passed twice
through the Rust listener. The search port returned 404 for a session read.
The web port returned 503 before and after Node ran, and 404 for an unknown
API route with Node running. Both TCP ports closed on SIGTERM. No launcher
default changed. The paired comparison needs the R1-1c launcher.
