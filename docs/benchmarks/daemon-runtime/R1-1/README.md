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

## Launcher opt-in and rollback

The Go launcher defaults to Node. With `CODEBERG_WEB_RUNTIME=rust`, it
requires the bundle manifest and the daemon capability before starting
the search daemon. A failed check stops startup with recovery instructions.
Only the Rust listener binds the public browser port. The launcher's
browser handoff waits for the private socket.

Use a release launcher and a source checkout with all three components built.
The harness isolates the launch environment, so provide a wrapper to select
Rust for the candidate. Run from the checkout with absolute launcher paths.

```sh
export LAUNCHER=/absolute/path/to/codeberg
work=$(mktemp -d)
printf '#!/bin/sh\nCODEBERG_WEB_RUNTIME=rust exec "%s" "$@"\n' "$LAUNCHER" > "$work/rust"
chmod +x "$work/rust"

python -m scripts.perf.runtime_startup "$LAUNCHER"
python -m scripts.perf.runtime_contract "$work/rust"
python -m scripts.perf.runtime_rollout "$LAUNCHER"
python -m scripts.perf.runtime_bench --a "$LAUNCHER" . --b "$work/rust" . \
  --pairs 5 --chats 90 --inputs 51 --out "$work/launch"
```

The rollback replay checks listener ownership on both launches, writes a demo
answer through Rust and opens the same store in direct Node mode. It compares
the full saved record, list and remaining events after a midpoint cursor.
An initial comparison ran before asynchronous title metadata settled. Waiting
for the fingerprint before taking the snapshot preserved full equality.

### Timing results

Both modes used the same release executable, agent, Chromium and Linux host.
The control kept the R0-4b direct Node path in the new build to isolate the
listener choice. Vectors were off. The [first five pairs](first/summary.json)
([samples](first/samples.jsonl)) overlapped a separate rollback check.
The [repeat](repeat/summary.json) ([samples](repeat/samples.jsonl)) ran without
that check. An isolated idle measurement ran throughout. All 20 launches
and 40 answers passed the saved-content checks. Do not compare the
`healthy_proxy` log marker across modes. Rust mode prints it later, when
the private listener is ready.

| Repeat, ms | Direct median | Rust median | Median paired change | Largest absolute change |
|---|---:|---:|---:|---:|
| HTML | 578.62 | 574.56 | −34.68 | 80.86 |
| First row | 1153.31 | 1267.16 | +92.44 | 289.08 |
| Launch to first text | 1890.61 | 2023.76 | +128.04 | 631.38 |
| Submit to first text | 384.00 | 427.20 | +53.10 | 114.80 |
| Repeat submit to text | 184.70 | 187.70 | +8.60 | 41.50 |

No speedup established. Submit to first text was slower in both comparisons
(+21.8 and +53.1 ms paired medians), near the 57 ms investigation threshold
on repeat. Keep the Rust path opt-in and remeasure before any default change.
