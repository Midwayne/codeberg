# Native actions and launcher controls

Run from the repository root on Linux using the packaged launcher and
release tree. Every replay creates disposable project data. Both web
listeners still start Node. Worker counts refer to separate Rust
`codeberg-d --agent-worker` starts during the observed phases. They
exclude pre-launch migrations and do not count model calls.

## Check native directory actions

Parent `4c406022`. Verify the picker and config opener with Linux stand-ins
in the synthetic home. No window opens. The first assertion assumed 503
when there is no display. The documented picker result is 501, distinct
from failure of an existing opener.

```sh
python -m scripts.perf.runtime_directories "$LAUNCHER" --root "$RELEASE_ROOT"
```

Both listeners rejected cross-origin calls before starting either
helper. A failing opener returned 503 and the manual recovery directory.
A successful opener ignored a browser-supplied path. Picker cancellation,
busy response, termination after disconnect and subsequent selection of
a path containing spaces all passed. The agent still opens configuration
and forwards selection to the daemon. No macOS or Windows claim.
Revert the Linux replay to remove.

## Check private update and search controls

Parent `fb5b27be`. Verify the browser contract with a replacement loopback
control address and synthetic marker. Require the status probe to
confirm the stub before issuing any simulated restart. The launcher
never receives an update request from this test.

```sh
python -m scripts.perf.runtime_updates "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_tools "$LAUNCHER" --root "$RELEASE_ROOT"
```

Both listeners returned status, dispatched one check, rejected a stale
restart with 409 and accepted the selected version with 202. Invalid
status returned 503. Cross-origin calls never reached the stub. A child
opener checked that no update or search control variables were present.
See also [search controls](../R3-3/README.md#search-controls).

Keep the current client in Node. Moving it requires a private handoff
from Go to Rust, a single search configuration owner and a rollback
test with an older launcher. No live update, actual restart or speed
claim. Revert the update fixture to remove.

## Audit command fallback and private routes

Parent `6e487c51`. Expand literal route discovery to the daemon web listener
and its private writer. The test found the undocumented model settings
commit endpoint. Dynamic suffixes still require manual review.

```sh
python -m unittest discover -s scripts/perf -p 'test_runtime*.py'
python -m scripts.perf.runtime_commands "$LAUNCHER" --root "$RELEASE_ROOT"
```

The first comparison assumed metadata was available before setup.
Both listeners return 500 without configuration and 200 with the
synthetic catalog. Keep this limitation visible. Command lists and
metadata matched for both projects. A stale URL from a previous launch
caused an early handoff in the harness. Clear the marker before restart.

With only the disposable Node process paused, Rust still served the
project catalog but command completion stalled. Resuming Node restored
the response. Keep the proxy and eager Node startup pending route
ownership and the remaining R2 and R3 gates. Revert the inventory and
probe together. This audit does not claim exhaustive dynamic coverage.

## Metadata during setup

R3-5d · Parent `b69bdd15` returned 500 for workspace metadata when
no model was available. Require a title and a boolean Learning capability
before setup. The handler should preserve invalid settings errors and
continue using the configured default when one is available.

```sh
make agent-check
python -m scripts.perf.runtime_commands "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_setup "$LAUNCHER" --root "$RELEASE_ROOT"
```

The first fix handled an absent catalog. The second fixture reproduced
the error with a valid catalog and no credentials. Classifying unavailable
providers during catalog filtering covers both inputs. An empty or invalid
catalog still fails validation. The isolated build needed a blank-line
lint correction and the full source markers for launcher discovery.
Direct and proxied metadata matched in all three configurations, malformed
saved choices still failed, and five setup states matched across listeners.

No routes moved. Revert the catalog error type, metadata fallback and
updated command replay together to restore the previous 500. No speed claim.

The full agent check passed 2,274 tests with 23 skipped and the Vite
chunk size warning. Both packaged replays passed again after resuming.
Chromium opened Troubleshooting before any project or model setup.

## Public update responses

R3-5b1 · Parent `595b21e2`. The Go launcher still owns update state.
The browser server in Node now returns only documented status fields,
including when accessed through the Rust listener. A simulated newer
bridge added a nested diagnostic to an otherwise valid status. The old
server returned it to the browser. A second test showed that a private
value in the message field could also be returned.

The public field list shares the optional text keys with the existing
validator. Unknown fields are omitted for version compatibility.
A known field containing a literal nonempty control address or token
makes the status invalid (503). A private refusal keeps HTTP 409 and
uses the existing generic reason. Ordinary refusal text and all documented
fields remain available. This checks exact configured values only.
It does not establish a general-purpose redaction policy.

```sh
(cd agent && node_modules/.bin/vitest run src/web/update/routes.test.ts)
make agent-check
python -m scripts.perf.runtime_updates "$LAUNCHER" --root "$RELEASE_ROOT"
```

Use the [control fixture](#check-private-update-and-search-controls)
with the synthetic marker. Both new route tests and the packaged replay
failed on the old behavior. Seven focused route tests passed after the
change. The scratch stack initially missed the launcher discovery scripts.
With the source markers restored, both Linux listeners made exactly eight
requests to the stub in order, including stale, accepted and private
restart replies. Cross-origin requests were refused and the opener
inherited no private settings. No real update check or restart took place.

No timing or resource claim. Reverting the filter would restore the
observed disclosure on synthetic replies. Keep the filter during any
routing rollback. The Rust listener still proxies these requests. An
offline comparison comes before any live bridge handoff.

The final packaged replay passed on both listeners. Agent and UI checks
passed with 2,280 tests, 23 skipped, 12 lint tests and a Vite chunk warning.
Chromium opened Troubleshooting and verified the new recovery guidance
before any project or model was configured.

## Offline update response comparison

R3-5b2 · Parent `ac847a86`. Compare a Rust example reading one synthetic
launcher reply on stdin with the same reply through each browser listener.
The example has no URL selection, network client, launcher credentials or
production routing. It uses only the marker and address of the stub.

```sh
cargo build --locked --release --all-features --example update_compare
python -m scripts.perf.runtime_update_contract "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$CARGO_TARGET_DIR/release/examples/update_compare"
python -m scripts.perf.runtime_updates "$LAUNCHER" --root "$RELEASE_ROOT"
make check
```

Set `CARGO_TARGET_DIR` to the release build directory's parent. Use the
same synthetic Linux setup as [public update responses](#public-update-responses).
Without the reader the replay failed. All 31 replies per listener then
matched HTTP status and JSON. The browser responses required no-store.
Each stub recorded only the initial GET and 31 status GETs. Cases include
all eight states, optional fields, unknown diagnostics, invalid progress,
a foreign release link, malformed JSON, unavailable service and refusal
text at the 200 UTF-16 code unit boundary. The runner checked that private
fixture values were absent from the browser payload and both output
streams. Simulated restarts and checks still passed separately.

No performance or resource claim. This is a finite sample, with no live
handoff, HTTP client, transport deadline or compatibility negotiation.
Remove the example and fixture to revert. Keep control dispatch in Node.

The release example built with all features. Formatting, Clippy and
175 Rust tests passed. The macOS CoreML registration test was ignored
on Linux.

## Inherited launcher controls

R3-5b3 · Parent `c29a6717`. An inherited control address or token belongs
to a different run. A Linux stand-in rejected all three parent launch
paths when those settings were present. A separate merge test caught
a stale value alongside an explicit replacement.

Filter inherited search and update settings from the capability probe,
daemon and browser opener. Preserve similarly named unrelated settings
and the launcher's explicit front-end overrides. The managed Node server
still receives its own controls and removes them from child environments.

```sh
make launcher-check
(cd launcher && go test ./internal/run -run 'TestRuntime(HelpersIgnore|EnvironmentRetains)' -count=10)
(cd launcher && go build -o "$LAUNCHER" ./cmd/codeberg)
python -m scripts.perf.runtime_updates "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_tools "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_update_contract "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$CARGO_TARGET_DIR/release/examples/update_compare"
```

Size lint, vet, tests and ten repeats passed. Both packaged Linux listeners
passed update and search replays plus 31 status comparisons each. Synthetic
controls only. No update, restart, performance or cross-platform claim.
No handoff to Rust. An older launcher restores the previous inheritance
behavior, so clear inherited controls before testing rollback.

## Offline update handoff

R3-5b4 · Parent `f926ebec`. A Go test passes a synthetic version, port
and token to a Rust example through one child stdin pipe. No production
process uses the handoff. The existing launcher still supplies its own
controls to Node. The example only verifies the payload in this mode.

```sh
cargo build --locked --release --all-features --example update_compare
cargo test --locked --release --all-features --example update_compare
export CODEBERG_TEST_UPDATE_READER="$CARGO_TARGET_DIR/release/examples/update_compare"
(cd launcher && go test -count=10 ./internal/control)
make launcher-check
make check
```

Use the same target directory as the [response comparison](#offline-update-response-comparison).
The Go sender accepts the launcher's canonical IPv4 loopback URL and
64 lowercase hex characters. Only a nonzero port crosses the pipe with
the version and token. Rust accepts version 1, caps input at 256 bytes
and rejects unknown fields, truncated or multiple documents and invalid
port or token values. No diagnostic includes the payload.

The sender test failed before implementation. The old reader then failed
the pipe test. Ten repeats passed with an empty child environment, a
single fixed mode argument, constant success output and a rejected
malformed token-only input. The pipe test skips without the reader path.
Both Rust example tests, launcher checks, formatting, Clippy, 175 Rust
tests and 31 response cases on each listener passed. CoreML ignored on
Linux. No latency or resource claim.

Remove the unused encoder, reader mode and fixtures to revert. A production
handoff still needs version negotiation, read deadlines, owner selection
and old-launcher rollback. No control request was issued by the reader.

## Test bridge status reader

R3-5b5 · Parent `f6842a1b`. The Rust example accepts an explicit
`--status` mode for a disposable Go bridge. It uses one IPv4 loopback
connection, one GET to the root path and a five-second deadline covering
connect, headers and body. No redirect, retry, environment proxy or
mutation. Input still requires the finite stdin handoff. Status bodies
are limited to 64 KiB before JSON decoding. Transport failures return
the generic 503 response. The existing response projection filters the
test bridge address and token.

```sh
cargo build --locked --release --all-features --example update_compare
export CODEBERG_TEST_UPDATE_READER="$CARGO_TARGET_DIR/release/examples/update_compare"
(cd launcher && go test -v -count=2 ./internal/control)
cargo test --locked --release --all-features --example update_compare
make launcher-check
make check
```

Use the [offline setup](#offline-update-handoff) and let the Go test
create the short-lived authenticated bridge. No running installation or
stored credentials are used. The old reader failed all five cases.
Success, redirect, oversized body, reflected authorization and stalled
body then passed. Every case reached the test handler exactly once.
The first stalled response ended in 5.02 seconds. Both repeats, two
Rust handoff tests, launcher checks, 175 Rust tests and both sets of 31
offline comparisons passed. One macOS test ignored on Linux. The
cross-language checks skip unless the example path is configured.

No production owner or resource change. Remove the example client and
test to revert. The existing Node client still needs matching response
limits and redirect handling before comparing transport behavior.

## Bounded update responses

R3-5b6 · Parent `7adc3c3d`. The Node client now rejects redirects on
status, check and restart calls. It reuses the streaming web response
reader with strict UTF-8 and a 64 KiB limit before JSON parsing or refusal
handling. Oversize or invalid transport data returns the same generic
503 as an unavailable service. Ordinary refusals still return 409.

Four focused tests initially failed on redirects, multibyte sizes,
oversized refusals and malformed UTF-8. The extended comparison caught
the old Node limit and then the offline Rust filter bypassing the size
check. Both now accept exactly 64 KiB, reject one extra byte and handle
a leading UTF-8 byte-order mark consistently. Shared reader tests cover
split characters, cancellation, lock release and text-only byte budgets.

```sh
make agent-check
make check
cargo build --locked --release --all-features --example update_compare
export CODEBERG_TEST_UPDATE_READER="$CARGO_TARGET_DIR/release/examples/update_compare"
cargo test --locked --release --all-features --example update_compare
make launcher-check
python -m scripts.perf.runtime_updates "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_update_contract "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$CODEBERG_TEST_UPDATE_READER"
```

Use the [offline comparison setup](#offline-update-response-comparison).
Both packaged listeners matched 35 replies each and passed the separate
dispatch replay. Launcher checks, both Rust example tests, 175 Rust tests,
2,286 agent tests and 12 lint tests passed. CoreML ignored on Linux,
23 agent tests skipped and the Vite chunk warning remains. Chromium
verified the new Troubleshooting guidance before project or model setup.

No routing, performance or resource claim. Revert the client, shared
reader extraction and offline comparison changes together on a fixture
to reproduce the original behavior. Keep the limits on routing rollback.

## Private update status

R3-5b7 · Parent `28c242d6`. Only the Unix browser listener with explicit
`--local-projects-v1 --update-status-v1` accepts the private handoff and
serves status. The launcher does not select it. The release example and
daemon share the same parser, bounded client and response filter.
See the [HTTP contract](../../../../backend/docs/http.md#browser-update-status).

```sh
cargo build --locked --release --all-features --bin codeberg-d --example update_compare
export CODEBERG_TEST_UPDATE_READER="$CARGO_TARGET_DIR/release/examples/update_compare"
python -m scripts.perf.runtime_update_listener "$CARGO_TARGET_DIR/release/codeberg-d"
python -m scripts.perf.runtime_updates "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_update_contract "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$CODEBERG_TEST_UPDATE_READER"
(cd launcher && go test ./internal/control -count=1)
make check
```

Use disposable Linux homes. The old listener exited on the new flag.
The scratch build needed the version and configuration files, then a
thread-safe client error type for the asynchronous handler. The new
listener rejected an unsupported version and an unfinished input pipe
without logging the token. Without Node, three permitted origins produced
exactly three authorized GETs and uncached status. The search API, a
foreign origin and a wrong method could not read it. Update checks and
restarts still encountered the missing proxy. Without the flag before and
after the trial, status also needed that proxy.

Both normal packaged listeners passed the dispatch replay and 35 status
comparisons each. The Go control tests passed with the release reader.
No CPU, latency or memory claim. No active installation was used.
Rollback requires removing the flag and stdin handoff together and keeping
the normal Node control environment. Launcher selection awaits measured
benefit and compatibility tests.

Formatting, Clippy and 177 Rust tests passed. The two handoff tests now
run in the library suite. The macOS CoreML test was ignored on Linux.

## Packaged update status

On parent `5ffe93ac`, compare the unchanged launcher (A) with a
[temporary launcher patch](status/status.patch) (B). Only explicit Rust
projects with a compatible daemon and an update bridge select the private
GET. Node still handles mutations. Production launchers remain unchanged.

Use Linux, built agent assets, a release daemon under the checkout root
and development launchers so no real updates run. From the parent, set
`patch` to the absolute path of the fixture above.

```sh
scratch=$(mktemp -d)
git archive 5ffe93ac launcher | tar -x -C "$scratch"
(cd "$scratch/launcher" && go build -o "$scratch/codeberg" ./cmd/codeberg)
python -m scripts.perf.runtime_update_bench "$scratch/codeberg" --root "$PWD"
(cd "$scratch" && git apply --unidiff-zero "$patch")
mkdir "$scratch/test"
(cd "$scratch/launcher" && go test ./internal/run ./internal/control &&
    go build -o "$scratch/test/codeberg" ./cmd/codeberg)
python -m scripts.perf.runtime_update_bench "$scratch/codeberg" --root "$PWD" \
    --candidate "$scratch/test/codeberg"
```

Five alternating pairs per run, warm binaries, disposable two-project
homes, demo chat, vectors off. Linux 6.18.64, EPYC 9V74, two CPUs,
8 GiB, Go 1.27.4, Node 24.22.3, Rust 1.101.0. Require a paired median
saving on 100 uncached reads above both 10% of A and the largest
[unchanged pair difference](status/status-control.json). Limit first
answer regressions to the smaller of that metric's control maximum and
R0-2a (184 ms from submit, 687.84 ms from launch).

[Comparison samples](status/status-comparison.json), in milliseconds.
Deltas are medians of paired B minus A.

| Metric | A median | B median | Delta | Control max absolute delta |
| --- | ---: | ---: | ---: | ---: |
| 100 reads | 212.37 | 77.61 | -136.29 | 102.83 |
| First status | 21.79 | 1.74 | -20.05 | 34.55 |
| Submit to text | 188.94 | 193.61 | +13.48 | 157.89 |
| Launch to text | 755.26 | 686.11 | -54.05 | 275.56 |
| Submit to saved | 228.34 | 242.72 | +15.53 | 157.55 |

All five batches improved (A 200.30–348.95, B 73.58–115.60). Median
summed process CPU during the batch was 220/50 ms and final summed RSS
133.9/128.6 MiB. These are observations with coarse CPU accounting and
shared pages counted per process. Only repeated reads cleared the speed
threshold. No idle, search, queue or live updater claim.

Labeling A as the candidate failed the daemon flag check. Each B launch
served identical status with Node paused after a verified saved answer.
With the release daemon from `28c242d6` under a separate root, B as the
positional launcher passed one proxy trial without the flag, including
100 reads and a saved answer. A with the new daemon is the rollback.
Launcher checks passed. Keep the patch isolated pending disconnect and
timeout coverage and the remaining rollout gates.

## Update disconnects

Run on the release daemon from `7ebf49b5` with temporary homes and a
loopback fixture. No Node, real updater or search service is required.

```sh
python -m scripts.perf.runtime_update_disconnect "$CARGO_TARGET_DIR/release/codeberg-d"
python -m scripts.perf.runtime_update_listener "$CARGO_TARGET_DIR/release/codeberg-d"
python -m unittest discover -s scripts/perf -p 'test_runtime*.py'
```

The fixture sends headers and one byte of an unfinished response. Leaving
the browser connected failed the two-second socket closure check as
expected. With the browser closed, the upstream socket reached EOF in
0.1, 0.1 and 21.5 ms. A concurrent read succeeded before cancellation.
A separate stalled read returned an uncached 503 with a public error
after 5.0040, 5.0093 and 5.0056 seconds. The socket closed and another
read succeeded. No extra connection arrived during the 200 ms retry
check. Origin, rollback and 17 harness tests passed. These checks cover
the explicit GET only. They do not establish cancellation of mutations.

## Managed search replies

Against `188b2dd1`, five new cases first failed for public diagnostics,
a bridge used as a worker, invalid UTF-8, excess bytes and a redirect.
A sixth showed that comparing just the spelling missed a loopback alias.
The worker check now compares normalized origins with both controls.
Search and update share a strict 64 KiB UTF-8 reader. Search keeps
ordinary service errors, hides exact private values and rejects malformed
JSON without forwarding parser diagnostics. A real local redirect test
checks that a PUT reaches only the original listener.

```sh
make agent-check
python -m scripts.perf.runtime_tools "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_updates "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_update_contract "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$CODEBERG_TEST_UPDATE_READER"
```

Use the unchanged development launcher and built agent. Both listeners
passed synthetic search restore, inspection, cancellation and disable,
simulated update operations and 35 update comparisons each. The focused
agent run passed 57 tests. Node still owns search. No real service was
installed and no performance claim is made. Reverting the agent change
restores the previous response handling and its disclosure risk.

The first full run saw the alias regression during implementation.
The fresh run passed 2,292 tests with 23 skipped, plus 12 lint tests,
type checks and both builds. Vite warned about large chunks. Chromium
opened Tools and its new recovery instructions before project or model
setup through the standalone Rust listener.

## Offline managed search

Compare the public status and optional message with Settings → Tools
in disposable homes. Build the agent and use a development launcher.
The preload replaces both private addresses and tokens with synthetic
values before startup and intercepts managed search. No worker runs.
The Rust example reads one JSON fixture from stdin. The URL parser is
a development dependency already present in the lockfile.

```sh
make check
cargo build --locked --release --all-features --example managed_search_compare
python -m scripts.perf.runtime_search_contract "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$CARGO_TARGET_DIR/release/examples/managed_search_compare"
```

An unrelated update reader failed the comparison. The first search
reader matched the enabled cases and failed when the preference was
off but the worker still reported ready. Require the same stop error
as Tools before evaluating a ready endpoint. Both listeners matched
26 enabled and four disabled replies each, including loopback aliases,
private values, malformed fields, excess bytes and the exact byte limit.
Each launch made one synthetic restore PUT and one GET per case with
unchanged preferences. No endpoint, token or private message is emitted
by the example. This does not exercise transport or settings writes.
Revert the example, test dependency and replay together.

The original session search example already uses `search_compare`.
That executable rejected the managed fixture. The separate
`managed_search_compare` executable passed the full replay. Verified
the unchanged session example on an empty message array. Formatting,
Clippy and 177 Rust tests passed with one macOS-only test ignored.

## Private control headers

The shared Go listener used the first header value and treated a missing
Bearer prefix as a raw credential. In a disposable loopback test, all four
invalid requests reached the counting handler before the fix. Each had
the correct secret. They used a bare token, duplicate credentials, an
empty Origin or two Origin fields starting with an empty value.

```sh
export CODEBERG_TEST_UPDATE_READER="$CARGO_TARGET_DIR/release/examples/update_compare"
(cd launcher && go test -count=1 ./internal/control ./internal/searxng)
make launcher-check
```

Require exactly one Bearer credential and no Origin header, including
empty values. Keep constant-time token comparison. The search test
now omits Origin for valid server calls. All four invalid requests
returned 401 with no dispatch. The Rust update reader passed against
the Go bridge. With a development launcher and fresh homes, both browser
listeners returned unsupported development update status and disabled
managed search for GET and an explicit disable PUT. No worker was enabled.
Reverting this change would allow ambiguous requests again.

## Separate control credentials

Parent `d66b1a54` had only the update handoff. The new Go tests first
lacked a paired encoder. With just the encoder, the old Rust reader
refused the valid pair. The offline format now names search and update,
each using the existing version 1 port and token fields. The entire
pair must fit in 256 bytes. Only the comparison example accepts this
pair. No startup command or environment variable changed.

```sh
cargo build --locked --release --all-features --example update_compare --example managed_search_compare
export CODEBERG_TEST_UPDATE_READER="$CARGO_TARGET_DIR/release/examples/update_compare"
export CODEBERG_TEST_SEARCH_READER="$CARGO_TARGET_DIR/release/examples/managed_search_compare"
(cd launcher && go test -count=1 ./internal/control)
make launcher-check
make check
python -m scripts.perf.runtime_search_contract "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$CODEBERG_TEST_SEARCH_READER"
python -m scripts.perf.runtime_update_contract "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$CODEBERG_TEST_UPDATE_READER"
```

The child received only stdin with an empty environment. Go verified
the two identities and rejected shared or malformed credentials in
either position. Rust accepted the valid pair and returned a single
generic refusal for ten invalid inputs including repeated fields,
truncation, wrong version and shared ports or tokens. The update-only
reader still accepted its original payload. Both packaged listeners
matched 30 synthetic search and 35 update replies apiece. This proves
input validation only. Revert the paired encoder, decoder and example
mode together to keep the original update format.

## Private search inspection

The paired reader on `d1f68ccd` refused all four new transport cases.
The comparison example now accepts `--status` with paired credentials
on stdin. Only the disposable search control receives a GET. A second
loopback HTTP server counts all requests before authentication so even
a redirect without credentials fails the check. No worker is started.
The URL parser is now a direct backend dependency at the locked version.

```sh
cargo build --release --locked --all-features --bin codeberg-d \
    --example update_compare --example managed_search_compare
export CODEBERG_TEST_UPDATE_READER="$CARGO_TARGET_DIR/release/examples/update_compare"
export CODEBERG_TEST_SEARCH_READER="$CARGO_TARGET_DIR/release/examples/managed_search_compare"
(cd launcher && go test -count=1 ./internal/control)
make launcher-check
make check
python -m scripts.perf.runtime_update_listener "$CARGO_TARGET_DIR/release/codeberg-d"
python -m scripts.perf.runtime_update_disconnect "$CARGO_TARGET_DIR/release/codeberg-d"
```

The authorized search read returned public ready status without the
worker address. A message containing the other token, a worker at the
other endpoint and a redirect all returned errors. Each case made one
search GET and zero update requests. The shared client retained the
update deadline (5.0084 s), disconnect cleanup (0.1 ms), origin and
rollback behavior. Repeating the separate credentials replays matched
30 search and 35 update replies on each listener. No browser route
selects this search reader. Revert the shared transport and example
together to restore the update-only implementation.

## Read only Tools snapshots

Parent `14cfef47` rejected the new `--tools` comparison mode. The
example accepts a synthetic preferences document and optional simulated
worker result over stdin. Rust resolves defaults and provider precedence
without opening a project, writing a preference or contacting a worker.

```sh
cargo build --release --locked --all-features --example managed_search_compare
python -m scripts.perf.runtime_tool_contract "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$CARGO_TARGET_DIR/release/examples/managed_search_compare"
make check
```

Both packaged listeners matched the full HTTP status and JSON body for
14 snapshots in each of four setups (112 responses total). Cases cover
missing and invalid settings, legacy and explicit proactive choices,
token limits and suffixes, web access disabled, external and missing
providers and simulated managed worker states. Inspection left every
file unchanged. Only the startup restore issued a synthetic PUT.
Invalid files skipped inspection and no private endpoint appeared.

This only establishes steady-state parity. A separate held-disable
probe showed an independent read can observe a transitional error.
Keep Node serialization pending an ordering gate. Revert the projection,
example mode and replay together. No route or default changed.

## Tools ordering gate

Parent `13525df6`. Require an independent inspection to agree with
the browser when a preference write overlaps a worker transition.
Use disposable homes with search completely simulated.

```sh
reader="$CARGO_TARGET_DIR/release/examples/managed_search_compare"
python -m scripts.perf.runtime_tool_order "$LAUNCHER" --root "$RELEASE_ROOT" --reader "$reader"
python -m scripts.perf.runtime_tool_order "$LAUNCHER" --root "$RELEASE_ROOT" --reader "$reader" \
    --require-independent-parity
```

**Blocked.** The second command fails on the first mismatch. The first
reports both listeners and verifies the current queue. Node HTTP
diagnostics confirmed the GET arrived while a simulated disable was
paused after the preference file changed. For 200 ms neither request
completed. The offline reader saw the disabled preference and the last
ready worker response. It reported an error. After release, the queued
GET and PUT both returned disabled. Independent snapshots matched the
full response before and after the transition.

All three trials per listener reproduced the mismatch. Each logged
only startup restore, initial GET, disable and final GET, in that order.
The initial probe used a fixed ready response. The committed replay
captures the actual last simulated worker reply. Keep inspection,
restore and mutations ordered by one owner. Do not hide real stop
errors or add a timed retry. Removing this replay leaves the existing
Node serialization intact.

## Proposed Tools changes

Parent `5e6693a0` lacked the offline `--change` mode. Compare each
proposed document and HTTP result with the actual Node writer in a
disposable home. The Rust example never opens the file. The preload
removes managed search and supplies a synthetic update endpoint.

```sh
cargo build --locked --release --all-features --example managed_search_compare
python -m scripts.perf.runtime_tool_changes "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$CARGO_TARGET_DIR/release/examples/managed_search_compare"
make check
```

Seventeen cases with web access on and off across both listeners matched
68 status codes, JSON bodies and successful saved documents. Rejected
requests left previous bytes untouched. Cases include partial updates,
unknown fields, non-booleans, legacy proactive values, a deliberate
override and repair by disabling a switch. No worker ran. The comparison
uses parsed JSON and does not establish byte ordering, durability,
cancellation or safe concurrent ownership. Keep Node as the only writer.
Revert the proposal and example mode to remove this comparison.

## Tools document parity

Parent `fa67adcd` did not supply document bytes or the configure choice.
The expanded comparison first failed on enabling search in an empty
home. Repeat the proposed Tools changes commands above. The preload
now varies both web permission and managed worker availability. A
stateful synthetic bridge intercepts the managed operations.

All 136 cases matched across both browser listeners. The proposal uses
the existing key order, two-space indentation and trailing newline.
The comparison checks the raw UTF-8 file, parsed JSON, HTTP response,
and exactly one simulated configure PUT with the expected boolean for
each accepted managed change. Rejections preserved the previous file
and issued no configure request. Rust checks passed 177 tests with
one platform skip. All 17 harness tests passed.

Rust still writes no file and starts no worker. Keep the current
writer until atomic publication, shared ordering and browser task
cancellation are verified. Remove the serializer and expanded comparison
to return to logical JSON checks.

## Atomic Tools publication

On parent `9f5d47b5`, the new Unix integration test could not import a
shared destination. The model writer now uses the same fixed-destination
publication code as the scratch Tools test. The caller still owns
serialization and decides which predecessor is permitted. The model
service retains its existing lock, document validation, size cap and
revision check. No Tools HTTP route writes through Rust.

```sh
cargo test --release --locked --all-features --test tools_commit
make check
cargo build --release --locked --all-features --bin codeberg-d --example managed_search_compare
python -m scripts.perf.runtime_model_writes "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_writer_failure "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_tool_changes "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$CARGO_TARGET_DIR/release/examples/managed_search_compare"
```

A changed predecessor blocked publication without replacing the new
contents. Repairing the observed invalid preference created a mode 0600
file with the exact proposed bytes, no temporary residue and unchanged
model choices. A directory sync error can follow a successful rename.
Reconcile before retrying. This check cannot exclude an uncoordinated
external writer between the final read and rename. Keep one owner.

The release suite passed 178 Rust tests with one platform skip. After
the interruption, rebuilding and repeating the packaged checks confirmed
concurrent model saves, conflict rejection, repair, disconnected writer
refusal, Node restart and 136 Tools cases. Revert the shared publication
helper and restore the model writer implementation together.

## Serialized Tools owner

Against `97e9d3ed`, the Unix test first lacked an owner. A negative
control dropped the lock before publication and failed when inspection
returned during the held disable. The owner now acquires one lock
before admitting a save. The task holding it owns the commit, browser
cancellation and worker configuration. Dropping the request after
admission leaves that task running. Inspection waits for its completion.

```sh
cargo test --locked --release --all-features --test tools_order
make check
```

Use a fresh directory, real settings publication and simulated browser
and search controls. Abort the waiting caller after the file changes.
The following inspection must still wait through the held disable.
Release it and check the resulting disabled status and operation order.
A separate directory at the file path must refuse the write before
any effects and leave the queue available for a later valid save.

This protects callers of the same owner within one process. It does not
coordinate with a separate Node writer or survive process termination.
Keep Node selected until all operations use one owner and recovery and
real control integration pass. Revert the owner and its Unix tests
without changing the browser route.

## Tools commits and reopen

Parent `127054bd` lacked the comparison example's `--owner` mode.
The Unix example now creates a separate temporary home internally.
It accepts no paths. Apply each change to the Rust owner and discard
it before a second owner inspects the committed file with the same
simulated worker. Compare the commit, proposal and actual browser
response in independent homes.

```sh
make check
cargo build --release --locked --all-features --example managed_search_compare
python -m scripts.perf.runtime_tool_changes "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$CARGO_TARGET_DIR/release/examples/managed_search_compare"
```

All 136 cases matched. The replay checks exact file contents, public
status and body, configure intent, fresh inspection and unchanged
predecessors on rejection. It also checks cancellation callback counts,
without running browser tasks. A missing predecessor must remain absent.
Both listeners still matched 30 search responses each. The Go control
suite, 17 harness tests and 180 Rust tests passed with one platform skip.
This does not restart the worker. Keep Node selected until restoration
and control integration pass. Revert the example and harness changes.

## Tools startup restoration

Parent `dc33b0d1` rejected `--restore`. The disposable Rust owner
now serializes startup through the same gate as changes. Restore
reads the saved preference and configures the worker once. It does
not rewrite preferences or cancel browsers. The next inspection
observes the result without configuring again.

```sh
make check
cargo build --release --locked --all-features --example managed_search_compare
python -m scripts.perf.runtime_tool_restore "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$CARGO_TARGET_DIR/release/examples/managed_search_compare"
python -m scripts.perf.runtime_tool_changes "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$CARGO_TARGET_DIR/release/examples/managed_search_compare"
```

Compare missing, enabled, globally disabled, external provider and
invalid saved settings on both listeners. Record the simulated PUT
and GET sequence and compare the complete public status and JSON.
Invalid settings trigger no control call. One launch exited before
browser handoff after three cases. Its cause is unknown. A diagnostic
rerun passed all ten cases. No active installation was used.

Three further runs passed all 30 launch cases, followed by all 136
change comparisons. Rust checks passed 180 tests with one platform
skip. The 17 harness tests passed. This checks startup semantics with
a simulated service. Real control delivery and browser cancellation
remain gated. Revert the restore method, example mode and startup replay.

## Search configuration transport

On `98ef4758`, three configuration cases failed because the Rust
comparison client only supported inspection. The search operation now
distinguishes inspection and configuration. Only the search credential
in a validated pair can send a JSON PUT. Updates retain GET behavior.

```sh
cargo build --release --locked --all-features --bin codeberg-d \
    --example managed_search_compare --example update_compare
export CODEBERG_TEST_SEARCH_READER="$CARGO_TARGET_DIR/release/examples/managed_search_compare"
export CODEBERG_TEST_UPDATE_READER="$CARGO_TARGET_DIR/release/examples/update_compare"
(cd launcher && go test -count=1 ./internal/control)
make launcher-check
make check
```

Use only the test-created bridges. Enable and disable each issued one
authenticated PUT to the root with exactly one boolean and a JSON
content type. The redirect case produced an error, one request and zero
contacts with the update server. No installation ran. The private update
listener still enforced origin and rollback, released a disconnected
read in 0.4 ms and timed out a stalled read in 5.0038 seconds. Both
packaged listeners matched 30 search and 35 update cases each.

The example modes are for disposable fixtures. No normal launcher or
browser route selects them. Keep real mutations with Node until one
owner coordinates preferences and browser cancellation. Revert the
paired PUT support and example modes to return to read-only transport.

## Search shutdown across the bridge

Parent `8569d7cc` failed the new held shutdown sequence. Run only with
the disposable Go fixture. It supplies both controls, a fake managed
service and a counter for unexpected update requests. The comparison
example creates its own temporary directory.

```sh
cargo build --locked --release --all-features --example managed_search_compare
export CODEBERG_TEST_SEARCH_READER="$CARGO_TARGET_DIR/release/examples/managed_search_compare"
(cd launcher && go test -count=5 ./internal/searxng -run TestRustSettingsOwnerWaitsForSearchShutdown)
make launcher-check
make check
```

The Rust owner enables the service, waits for ready status and begins
a disable. After dispatch starts, the waiting caller disconnects. The
Go controller holds Stop until the Rust inspection has waited 100 ms.
Only after release may inspection return disabled. Five repetitions
passed with one start per run and zero requests to the update server.
The launcher suite, 180 Rust tests with one platform skip and 17 harness
tests passed. This addresses ordering for a single disposable owner.
The independent reader from R3-5b16 remains blocked. No browser tasks,
real service or live settings were involved. Remove the example mode
and Go test to roll back.

## Private turn settings

Compare the exact values and configure choice produced for each chat
turn by the TypeScript Tools store and a Rust projection. The script
bundles the real store with the agent's installed esbuild and uses
only synthetic values and a temporary settings directory. The first
bundle needed a CommonJS loader for YAML. After that correction parent
`3be5ea7b` rejected the new example mode.

```sh
cargo build --release --locked --all-features --example managed_search_compare
node scripts/perf/runtime_tool_environment.mjs "$CARGO_TARGET_DIR/release/examples/managed_search_compare"
make check
```

All 12 environments matched, including malformed preferences, an
unavailable provider, a starting worker, global disable, an external
endpoint and attempts to supply private control values. Comparison
uses stdin and returns a fixed success marker. The validated worker
URL stays private and is excluded from browser serialization. A
failed settings read disables optional tools. No chat or real search
service ran. Node still supplies the live agent environment. Revert
the projection and its comparison together.

Both packaged listeners still matched all 30 public search cases each,
ten startup cases and 136 update cases total. Rust checks passed 180
tests with one platform skip. Launcher checks and 17 harness tests
passed. This comparison uses an isolated projection and does not yet
put a chat turn in the same queue as settings changes.

## Serialized turn preparation

A turn queued behind an admitted save must use the committed switches
and refresh search only after the previous transition completes. Parent
`1a5340c5` had no owner operation for this test. The disposable Go
controller cycle also checks the private address before shutdown and its
absence afterwards, with no second start.

```sh
make check
cargo build --release --locked --all-features --example managed_search_compare
export CODEBERG_TEST_SEARCH_READER="$CARGO_TARGET_DIR/release/examples/managed_search_compare"
node scripts/perf/runtime_tool_environment.mjs "$CODEBERG_TEST_SEARCH_READER"
(cd launcher && go test -count=5 ./internal/searxng -run TestRustSettingsOwnerWaitsForSearchShutdown)
make launcher-check
python -m scripts.perf.runtime_tool_changes "$LAUNCHER" --root "$RELEASE_ROOT" --reader "$CODEBERG_TEST_SEARCH_READER"
```

Four ordering tests passed, including the malformed-file case with no
control calls. All five controller cycles, 12 private comparisons and
136 packaged update cases passed. The full checks passed 182 Rust tests
(one macOS skip), the launcher suite and 17 Python harness tests.
The owner remains isolated. Node still owns live settings and browser
cancellation. Revert the turn adapter and associated tests together.

## Scoped browser cancellation

A private cancellation must wait for active work and retained sessions
in the configured home. A caller cannot select a different file. The
direct Node store already waits for this cleanup. The new adapter adds a
dedicated Unix listener for a future remote owner. No startup flag,
browser route or launcher selection changed.

Parent `a07a83cf` had no listener for the new socket test. A first
experiment removing the await in a scratch copy sometimes passed because
the fake worker could exit before the response arrived. The revised
fixture holds the worker in its close operation. The same mutation then
failed the acknowledgement assertion. The correct implementation passed
three consecutive focused runs.

```sh
(cd agent && npx vitest run src/web/tools/browser-cancellation.test.ts)
make agent-check
```

The replay uses real child processes with a fake browser. It checks that
a second home remains open and that empty repeats are safe. Origins,
payloads, chunked framing and alternate routes cannot trigger cleanup.
The listener reuses the private web directory checks and refuses a
missing socket. Revert the adapter, fixture hold and tests together.

The initial full run overlapped the fixture edit and saw a closed
worker instead of the intermediate closing state. The test now waits
for the held state and awaits the stopped task in cleanup even after
an assertion fails. A clean run passed 2,295 tests with 23 skips and
12 lint tests.
Both builds passed with the existing Vite chunk-size warning.

## Browser cancellation acknowledgement

The TypeScript store persists a disable before awaiting local browser
cleanup. The isolated Rust owner must keep its gate through the equivalent
private round trip. Only a 204 confirms completion. A failed callback
leaves the switch off and returns an unconfirmed result. As with a
rejected local cleanup, the failed update skips the remaining search
configuration. An explicit save can retry. The new client waits at most
ten seconds, allowing for Node's five-second worker termination timer.

The parent Rust tree at `a07a83cf` lacked both the private control
adapter and the distinct error. The lost-connection test observes the
file and a blocked read while holding the callback, then disconnects,
reads the saved switch and retries. A separate test rejects 200, 307
and 500 replies. No user path or control credential goes in the request.

```sh
make check
cargo build --release --locked --all-features --example browser_cancel_compare --example managed_search_compare
node scripts/perf/runtime_browser_cancel.mjs "$CARGO_TARGET_DIR/release/examples/browser_cancel_compare"
node scripts/perf/runtime_tool_environment.mjs "$CARGO_TARGET_DIR/release/examples/managed_search_compare"
```

Five consecutive disposable Rust-to-Node runs closed a retained fake
browser, emptied the registry before acknowledgement and prevented a
new task using stale turn settings. The shared agent bundle helper
still matched all 12 turn environments. No external service, model,
production home or live launcher selection was used in the callback
replay. Revert the adapter, fallible cancellation and fixtures together.

Rust checks passed 184 tests with one macOS skip, plus 17 Python
harness tests and five Go controller cycles. The shared HTTP transport
passed private listener isolation, origin and rollback checks. The
disconnect replay measured 0.2 ms to close and a 5.0022 s deadline.
Both packaged listeners matched 30 search and 35 update responses each.
The first preference replay timed out before browser handoff while the
agent build was running. The cause was not established. Two diagnostic
runs with failure-log capture then passed all 136 changes and 10
startup cases each, without changing timeouts. Use the packaged
runtime_search_contract, runtime_update_contract, runtime_tool_changes
and runtime_tool_restore replays above with the rebuilt readers.

## Private Tools protocol

The agent needs one settings owner for inspection, startup, updates and
turn preparation. The direct TypeScript store already serializes these.
The isolated router accepts one tagged command, separates the change
payload from the action and reserves private environment values for
turn preparation. It has no public mount or launcher selection.

The test failed to import the router at parent `ef38e3e5`. The three
request replays now pass, including a valid write padded above the
32 KiB private limit, a foreign origin, conflicting fields, an invalid
file and a lost browser callback after the switch was saved. The 4 KiB
public limit is unchanged.

```sh
cargo test --release --locked --all-features --test tools_protocol
make check
python -m unittest discover -s scripts/perf -p 'test_runtime*.py'
```

Verification repeated after interruption passed 187 Rust tests (one
macOS skip), 17 harness tests and the preceding cancellation and 12
turn environment comparisons. This is an in-process protocol check.
Revert the router, its export and its tests together.

## Delegated Tools comparison

The direct TypeScript store is the reference. Parent `bc28c7fc` had
no agent client for the daemon's private protocol. The new client
reserves the action for the caller, nests browser input under change,
caps replies at 64 KiB and keeps the settings path fixed. A failed
read for a turn disables optional tools. An unconfirmed save never
falls back to another writer. Node still owns live Tools settings.

```sh
make agent-check
make check
cargo build --release --locked --all-features --example tool_owner_compare
node scripts/perf/runtime_tool_owner.mjs "$CARGO_TARGET_DIR/release/examples/tool_owner_compare"
```

The initial agent lint caught a packed error handler. After splitting
it, five independent pairs of disposable homes matched all four
actions, including exact saved bytes after four partial changes per
pair. Each replay also rejected invalid input and observed a committed
disable after the callback was unavailable. The client tests cover
dropped responses, malformed snapshots, oversized data, cancellation
before dispatch and unsafe turn fields. No real worker or model ran.

All 187 Rust tests passed with one macOS skip. The 17 harness tests,
12 private environment comparisons and retained-browser replay passed.
Revert the client, common disabled environment and comparison together.
The full agent checks passed 2,299 tests with 23 skips and 12 lint
tests. Both builds passed with the existing Vite chunk-size warning.

## Private Tools listener

Bind the Tools owner in the daemon without exposing its router on
either TCP listener. The daemon at `c1696597` did not recognize the
option and exited before readiness. The existing direct Node store
requires no such listener. This opt-in step establishes a contract,
with no timing improvement claimed. The launcher still omits the flag.

```sh
make check
cargo build --release --locked --all-features --bin codeberg-d
for replay in tools_listener update_listener update_disconnect; do
  python -m scripts.perf.runtime_$replay "$CARGO_TARGET_DIR/release/codeberg-d"
done
```

The isolated daemon replay rejects seven startup combinations including
a missing handoff pair, conflicting flags and reserved socket names.
It checks both public ports, the model writer, a saved preference,
private turn preparation and a missing cleanup acknowledgement. The
synthetic bridge records two authenticated search configurations and
one inspection. The update service receives no requests. The first
Clippy run flagged two redundant decoder closures. We passed the function
items directly and repeated verification.

Return to local ownership by stopping both processes and omitting the
option and paired handoff. Revert the listener wiring and shared helper
together. Do not enable an independent reader against a local writer.

The corrected build passed Clippy, 187 Rust tests with one macOS skip
and 17 harness tests. Both listener replays passed. The update disconnect
probe closed in 0.2 ms and the stalled request ended after 5.0030 s.

## Matched Tools startup

Both children must explicitly select delegation. The old Node build at
`d3368fc9` exited before listening with the extra flag. A parser test
also caught a misplaced option being ignored. The new mode prepares
the callback socket, waits for restoration and shares one client across
the settings routes and project turns. The existing local store still
handles startup when the option is absent.

```sh
make agent-check
cargo build --release --locked --all-features --bin codeberg-d
python -m scripts.perf.runtime_tools_stack "$CARGO_TARGET_DIR/release/codeberg-d" agent/dist/web.js
```

Three paired runs passed in separate scratch homes without a configured
model. Each verified authenticated restore and inspection, rejected
foreign origin, both values of the browser switch, action isolation,
callback cleanup and a 503 after removing the private owner socket.
Losing the socket left the file unchanged. No production launcher
selection or default changed. Stop both processes and omit the Tools
option and paired credentials to return to the local store.

All 58 focused tests and 17 harness tests passed. Agent checks passed
2,300 tests with 23 skips and 12 lint tests. The builds retained the
existing Vite chunk-size warning.

## Paired settings ordering

The independent-reader negative control still fails on parent
`4c1be6a5`. During a held disable, the saved switch is already off
but the previous worker still reports ready. The independent projection
returns an error while the serialized Node store returns disabled.

```sh
python -m scripts.perf.runtime_paired_order "$CARGO_TARGET_DIR/release/codeberg-d" agent/dist/web.js "$CARGO_TARGET_DIR/release/examples/managed_search_compare"
python -m scripts.perf.runtime_tool_order "$LAUNCHER" --root "$RELEASE_ROOT" --reader "$CARGO_TARGET_DIR/release/examples/managed_search_compare"
python -m unittest discover -s scripts/perf -p 'test_runtime*.py'
```

A concurrent simulated search service holds shutdown after the save,
so its own request queue cannot hide an early read. An agent diagnostic
marker confirms arrival of the browser GET. The inspection must stay
pending for the 200 ms observation window. The paired stack passed three
connected and three disconnected runs. Each returned disabled after
release with exactly four search calls, including startup and initial
inspection. Both local-store listener variants still reproduced the
negative control. The direct independent reader remains blocked.

Two inventory tests initially lacked their source and trace files in
a scratch copy. All 17 passed in the checkout, along with the paired
startup, isolated Tools and update listener replays. This changes
fixtures only. Revert the ordering replay and shared helpers together.

## Packaged Tools cost

**Claim.** Adding the private agent-to-daemon round trip increases
median time for 100 Tools reads beyond repeated-launch noise. Compare
parent `c90bd6f2` (A, local Node owner) with a [scratch launcher
patch](tools/launcher.patch) (B, paired owner). The production launcher
and manifest are unchanged. This experiment keeps Node on the request
path and makes no claim about a direct browser reader.

Linux 6.18.64 x86-64, AMD EPYC 9V74, two CPU quota, 8 GiB, Node 24.22.3,
Go 1.27.4, Rust 1.101.0 release with all features, Python 3.12.14.
Use built agent and UI assets, the release daemon and an installed
Python harness. Run from the checkout. The extra manifest field is only
for this known paired bundle in the scratch root.

```sh
scratch=$(mktemp -d)
mkdir -p "$scratch/base" "$scratch/candidate" "$scratch/root/agent"
git archive c90bd6f2 launcher | tar -x -C "$scratch/base"
git archive c90bd6f2 launcher Makefile Cargo.toml scripts/fetch-model.sh backend/Cargo.toml agent/package.json | tar -x -C "$scratch/candidate"
git archive c90bd6f2 Makefile Cargo.toml scripts/fetch-model.sh backend/Cargo.toml | tar -x -C "$scratch/root"
ln -s "$CARGO_TARGET_DIR" "$scratch/root/target"
cp -r agent/dist "$scratch/root/agent/"
ln -s "$PWD/agent/node_modules" "$scratch/root/agent/node_modules"
ln -s "$PWD/agent/web-ui" "$scratch/root/agent/web-ui"
sed -i 's/"writer":1,/"writer":1,"tools":1,/' "$scratch/root/agent/dist/web.protocol.json"
patch="$PWD/docs/benchmarks/daemon-runtime/R3-5/tools/launcher.patch"
(cd "$scratch/base/launcher" && go build -o ../codeberg ./cmd/codeberg)
python -m scripts.perf.runtime_tools_bench "$scratch/base/codeberg" --root "$scratch/root"
(cd "$scratch/candidate" && git apply --unidiff-zero "$patch" && make launcher-check)
(cd "$scratch/candidate/launcher" && go build -o ../codeberg ./cmd/codeberg)
python -m scripts.perf.runtime_tools_bench "$scratch/base/codeberg" --root "$scratch/root" --candidate "$scratch/candidate/codeberg"
```

Each trial uses a fresh synthetic citation fixture, one saved chat,
disabled managed search and the zero-delay demo provider. OS caches
remain warm. Both variants check the child options, port ownership,
identical uncached snapshots, a streamed and saved answer and stable
process membership. Five alternating pairs per run. All values below
are milliseconds. Paired deltas are B minus A.

| Metric | A median | B median | Paired median | Largest absolute control delta |
| --- | ---: | ---: | ---: | ---: |
| Browser handoff | 684.16 | 528.71 | -127.42 | 197.82 |
| First Tools read | 16.40 | 7.04 | -9.36 | 16.56 |
| Submit to text | 205.17 | 198.35 | -12.76 | 130.14 |
| Launch to text | 877.48 | 794.89 | -82.59 | 273.14 |
| Submit to saved | 252.70 | 278.60 | +25.90 | 206.02 |
| 100 reads | 346.55 | 361.71 | -78.63 | 224.18 |

[Identical-build control](tools/baseline.json) and [comparison](tools/comparison.json).
No median cleared the control spread. The repeated-read direction also
differs between paired and standalone medians. Summed median process
CPU was 370/390 ms and summed final RSS was 139.0/140.6 MiB during the
batch. Shared pages count in more than one process. Leave the launcher
unchanged. Do not infer cold-start, idle or real-provider performance.

An initial control used a different root and was repeated after aligning
the two fixtures. A mislabeled candidate failed the ownership check.
The scratch Go test initially lacked negotiation fields. Two config
tests then needed the checkout markers included above. After adding
them the scratch tests, lint and vet passed. The unmodified agent
manifest kept the candidate on local ownership. The shared benchmark
also passed the prior update-status comparison with Node paused.
Launcher checks and all 17 harness tests passed. Roll back by removing
the benchmark fixture and restoring the standalone update benchmark.

## Shared browser Tools reads

The opt-in browser GET must wait on the same owner used by private
updates. The independent projection from the earlier ordering experiment
remains unsafe. The daemon at parent `6f987886` exited before readiness
with the new reader flag. A replay without Node now holds a search
disable and sends a browser inspection during the hold. Both must
stay pending until release, then return identical disabled settings.
Without the reader flag a browser inspection still needs the agent.

```sh
make check
cargo build --release --locked --all-features --bin codeberg-d
for replay in tools_reader tools_listener update_listener update_disconnect; do
  python -m scripts.perf.runtime_$replay "$CARGO_TARGET_DIR/release/codeberg-d"
done
```

The first extended replay left a corrupt fixture in place after
checking the invalid-file response. Restoring the previous bytes
between cases fixed the setup. Three clean runs matched all 30 private
and public search outcomes, including malformed and oversized replies,
and kept worker addresses and control credentials out of responses.
Both pre-existing listener variants also passed all 30 cases each.
Foreign origin, uncached responses, missing agent for writes and the
separate search port were checked without a live worker. This is a
contract check only. Omit the reader flag to restore proxied GETs.

Full verification passed 187 Rust tests with one macOS skip, Clippy,
17 harness tests, nine startup refusals and both loss-of-client cases.
The paired startup and existing update paths passed, with update
disconnect at 0.1 ms and stalled request deadline at 5.0356 seconds.
The shipped launcher still omits both private Tools flags.

## Direct Tools read cost

On parent `3eb28e21`, serving a Tools snapshot directly from the shared
owner should reduce time for 500 consecutive reads beyond the maximum
same-build spread. This longer batch tests a different path from the
100-read delegation experiment. It does not measure a typical user session.

Repeat the [packaged setup](#packaged-tools-cost) with the current
release daemon and bundle. The launcher sources are unchanged from
that setup. Use its base binary, manually marked scratch manifest and
candidate source with the first patch applied. The same Linux host,
toolchains, warm caches, fresh homes, demo answers, browser port,
uncached response and membership checks apply. Add the [reader
patch](tools-reader/reader.patch) to the scratch candidate only.

```sh
python -m scripts.perf.runtime_tools_reader_bench "$scratch/base/codeberg" --root "$scratch/root"
reader="$PWD/docs/benchmarks/daemon-runtime/R3-5/tools-reader/reader.patch"
(cd "$scratch/candidate" && git apply --unidiff-zero "$reader" && make launcher-check)
(cd "$scratch/candidate/launcher" && go build -o ../codeberg ./cmd/codeberg)
python -m scripts.perf.runtime_tools_reader_bench "$scratch/base/codeberg" --root "$scratch/root" --candidate "$scratch/candidate/codeberg"
```

The previous candidate failed the reader check as intended. Its Go
negotiation test lacked the reader field before the patch. All five
paired launches then returned the same settings while Node was paused
after a saved answer. A is the local store, B the paired owner and
direct GET. Milliseconds from the [control](tools-reader/baseline.json)
and [comparison](tools-reader/comparison.json) runs follow.

| Metric | A median | B median | Paired B minus A | Largest absolute control delta |
| --- | ---: | ---: | ---: | ---: |
| Browser handoff | 638.83 | 546.90 | +28.38 | 167.09 |
| First Tools read | 10.71 | 1.64 | -7.47 | 9.97 |
| Submit to text | 200.29 | 246.44 | +37.77 | 365.56 |
| Launch to text | 882.99 | 809.65 | +68.06 | 532.72 |
| Submit to saved | 290.28 | 315.06 | +46.60 | 388.15 |
| 500 reads | 1186.91 | 570.62 | -711.77 | 506.42 |

All five batches improved. Only repeated reads exceeded the control
spread. Median summed process CPU was 1,220/390 ms and median summed
final RSS was 152.2/140.9 MiB. RSS can count shared pages multiple
times. No claim about idle, startup, first answer, real search or
writes. Keep the reader opt-in. Omit the daemon reader flag to roll
back to proxy reads. The temporary launcher is outside the product.

The shipped and patched launcher checks, all 17 harness tests and
one 100-read verification of each earlier benchmark passed.

## Browser Tools changes

Compare the same 14 browser requests against the agent proxy and
the opt-in direct handler on separate scratch homes. Both use the
same type of Rust owner. The daemon at `326df5fd` supported the
proxied cases and refused startup with the new option.

```sh
make check
cargo build --release --locked --all-features --bin codeberg-d
python -m scripts.perf.runtime_tools_mutations "$CARGO_TARGET_DIR/release/codeberg-d" agent/dist/web.js
```

The agent and UI must already be built. Remove the private command
socket in the direct run so a silent proxy cannot pass. Compare
statuses, content types, response bodies, search calls and saved bytes.
The cases include foreign origin, wrong method, absent or incorrect
media type, invalid JSON, invalid preferences, the exact 4 KiB boundary,
oversize input, a nested action name, partial changes and shutdown.
Removing the callback socket at the end yields a 503 with the switch
durably off in both runs. The first 13 comparisons passed before the
callback-loss case was added.

This flag makes no change to normal launches. It still requires Node
for browser cleanup. Remove just the mutation option on restart to
return PUT to the agent. No performance or lazy startup claim.

Three independent 14-case comparisons passed. Rust checks passed with
187 tests and one platform skip. All 17 harness tests, both listener
suites, update disconnect, direct reads and both paired ordering
cases passed alongside the paired startup and shutdown replay.

## Direct Tools disconnects

On Linux with the release daemon from 80ebdd84, run five times in
fresh temporary homes with no agent and a concurrent fake worker.

```sh
python -m scripts.perf.runtime_tools_disconnect "$CARGO_TARGET_DIR/release/codeberg-d"
```

A valid JSON object with a missing final byte in the declared HTTP
body left the file and worker unchanged. Closing a complete PUT after
the worker received disable left both a browser GET and a private
turn waiting for the full 200 ms observation window. Each request
then dispatched exactly once and saw search off and browser use on.
No update calls occurred. All five trials passed. Releasing the fake
worker before starting the readers made the ordering assertion fail.

The direct read and 14-case write replays and 17 harness tests passed.
This checks admission and serialization only. No real browser worker,
launcher, timing benefit or default change. Omit the replay to revert.

## Private update checks

Parent 8af0da11 exited before readiness with the extra check option.
The claim is one authenticated empty POST for an allowed check, zero
for rejected requests, and the same browser filtering as status. The
existing agent already handles checks. This experiment isolates whether
the browser listener can do that work without an agent process.

```sh
make check
cargo build --locked --release --all-features --bin codeberg-d
python -m scripts.perf.runtime_update_check "$CARGO_TARGET_DIR/release/codeberg-d"
python -m scripts.perf.runtime_updates "$LAUNCHER" --root "$RELEASE_ROOT"
```

Three Linux runs used fresh temporary homes and a fake loopback service.
Each observed five checks with no browser body or query forwarded.
An accepted reply became 200, a private refusal became a generic 409
and an exposed token, redirect and oversized response each produced 503.
Foreign origin, wrong media, wrong method, search listener and restart
sent nothing. Restarting with only status selected restored proxy behavior.
The packaged synthetic update replay passed on both browser listeners.

No actual check, download, installation or restart. The status handoff
is still exclusive with the Tools handoff. No timing claim or launcher
selection. Keep restart proxied until version handling is verified.

Rust formatting and Clippy passed, 187 tests passed with one platform
skip. All 17 harness tests, status isolation and disconnect, Tools
ordering and mutation parity passed. Unpaired, duplicate and reversed
check options failed before dispatch without logging the token.

## Launcher restart selection

On parent d0bcc6ba the private launcher handler ignored a JSON decoding
error and passed an empty version to the manager. An empty version accepts
any ready release. With the new test applied to the parent, eight invalid
requests signaled a restart, including a stale version cut off at the
4096 byte reader limit. The in-memory manager had no executable or consumer.

```sh
(cd launcher && go test -count=3 ./internal/update -run 'Test(RestartHandlerPreservesVersionSelection|HandlerServesStatusChecksAndRestarts)')
make launcher-check
(cd launcher && go build -o "$LAUNCHER" ./cmd/codeberg)
python -m scripts.perf.runtime_updates "$LAUNCHER" --root "$RELEASE_ROOT"
```

All three Linux runs refused the eight bad inputs with 400 and no signal.
A matching version at the limit succeeded, a stale version yielded 409,
and both empty-body and empty-object compatibility survived. Size lint,
vet and Go tests passed. Both packaged listeners passed synthetic update
replay. The replay replaces the bridge, so the Go tests establish actual
signal behavior. No live update, restart or performance claim.

This protects the private boundary only. The agent still maps malformed
browser bodies to absent versions before the request reaches Go.
Restore the parent handler to reproduce the previous behavior only in a
fixture. Keep live restart migration gated on validation at the browser.

## Browser restart validation

Parent 05cc322c hardened the private decoder, but the agent converted
invalid selections to an absent version before the launcher could
validate them. Five new HTTP cases failed on the parent. The packaged
synthetic bridge returned 503 rather than 400 for a numeric selection
because the agent had already dispatched it.

```sh
npm test --prefix agent -- src/web/update/routes.test.ts
make agent-check
python -m scripts.perf.runtime_updates "$LAUNCHER" --root "$RELEASE_ROOT"
```

The route now bounds input at 4096 bytes before parsing. Empty requests
and empty objects still express no selection. A malformed object,
non-string version, non-object or nonempty object missing its version
is rejected before dispatch. A disposable Node bundle also passed
a loopback fixture with the exact boundary, one extra byte, a stale
selection, private refusal and transport failure. No installation,
live restart or performance measurement.

All 12 focused tests, 12 lint tests, 2305 agent and UI tests (23 skipped),
17 harness tests, both packaged listener replays and the built agent
selection replay passed. Type checks and builds passed with the existing
Vite chunk warning. Restoring the parent route loses browser validation.

## Direct restart selection

Parent 8814e04b passed the synthetic agent cases and exited before
readiness with the proposed Rust option. The claim is equivalent
selection and refusal handling without repeating a restart request.

```sh
make check
cargo build --locked --release --all-features --bin codeberg-d
python -m scripts.perf.runtime_update_restart "$CARGO_TARGET_DIR/release/codeberg-d" agent/dist/web.js
python -m scripts.perf.runtime_updates "$LAUNCHER" --root "$RELEASE_ROOT"
```

Three Linux pairs ran the same assertions on the built agent and the
direct listener in separate temporary homes. No calls for wrong method,
search port, foreign origin, wrong media type, malformed or oversized
selections. Each service saw exactly six authenticated requests for the
two legacy forms, matching version at 4096 bytes, stale version, masked
refusal and failed reply. No body was sent for legacy selections. Version
bytes matched exactly for the rest. Restart without the new flag restored
proxy behavior and sent no private restart to the fixture.

Both packaged synthetic listeners, status, check, disconnect, Tools
ordering and 17 harness tests passed. No real release, restart, launcher
selection or timing claim. Keep proxying by default. An interrupted
response leaves the restart outcome unknown and must never trigger replay.

Rust formatting and Clippy passed, with 187 tests passed and one platform skip.

## Paired update access

Parent 705a1579 refused a combined launch. The existing Tools stdin
handoff already covers both controls. Sharing that validated pair should
allow independent update selection without a second pipe or a second
copy of either credential. Both projectors must exclude both origins
and both tokens, including refusal text.

```sh
make check
cargo build --locked --release --all-features --bin codeberg-d
python -m scripts.perf.runtime_paired_updates "$CARGO_TARGET_DIR/release/codeberg-d"
```

Three Linux runs started four fresh homes each, with status only,
status and check, all update actions and finally Tools without updates.
The fixture observed only selected calls. The final launch restored
the proxy path to an intentionally absent agent. All six restart
dispatches on the fully selected path matched the standalone contract.
Each of four sensitive values in turn was withheld from Tools, check
and restart replies. No credentials reached captured daemon output.
No actual service, install, restart or performance measurement.

Both listener suites, Tools ordering, direct reads, mutations and the
paired agent stack, isolated update checks and restart, packaged Node
and Rust update fixtures and 17 harness tests passed. This option
remains off in the shipped launcher. Agent cancellation is still needed
for browser shutdown.

Rust formatting, Clippy and 187 tests passed with one platform skip.

## Paired control reads

Claim on 17227439: the median paired reduction for 200 consecutive
Tools and update status pairs exceeds the largest repeated-launch
difference. Compare the unchanged development launcher with a scratch
build selecting the combined protocol. Only GETs, disabled search,
unsupported development updates and one scripted answer per home.
No update checks, installations, restarts or browser workers.

Use the [packaged setup](#packaged-tools-cost) with 17227439 in place
of c90bd6f2, including VERSION in the candidate archive and the current
release binary and rebuilt agent. Use its Linux host, toolchains, warm
caches, synthetic homes and scratch manifest. Apply the launcher patch
and [reader patch](tools-reader/reader.patch) in order. Replace the
benchmark commands with these from the checkout.

```sh
python -m scripts.perf.runtime_paired_bench "$scratch/base/codeberg" --root "$scratch/root"
paired="$PWD/docs/benchmarks/daemon-runtime/R3-5/paired/paired.patch"
(cd "$scratch/candidate" && git apply --unidiff-zero "$paired" && make launcher-check)
(cd "$scratch/candidate/launcher" && go build -o ../codeberg ./cmd/codeberg)
python -m scripts.perf.runtime_paired_bench "$scratch/base/codeberg" --root "$scratch/root" --candidate "$scratch/candidate/codeberg"
```

The reader-only scratch launcher failed the new environment test because
it still supplied update controls to Node. The first candidate exceeded
the Go file limit. Extracting negotiation restored size lint. Vet, Go
tests, patch application and 17 harness checks passed. Each candidate
launch checked the child environments for both controls and repeated
both reads with Node suspended after the scripted answer. All matched.

Five alternating pairs for the [control](paired/baseline.json) and
[comparison](paired/comparison.json). Medians in ms, with differences
computed within each pair before taking the median.

| Metric | Default | Combined | Paired change | Largest absolute control change |
|---|---:|---:|---:|---:|
| Browser handoff | 647.68 | 723.68 | +150.16 | 213.77 |
| Initial read pair | 20.53 | 2.74 | −17.79 | 18.55 |
| Submit to text | 243.74 | 204.58 | −12.63 | 71.40 |
| Launch to text | 972.89 | 903.89 | −76.16 | 238.19 |
| Submit to saved | 293.47 | 259.17 | +10.36 | 115.68 |
| 200 read pairs | 1047.94 | 315.94 | −671.84 | 341.72 |

All five batches improved. Median process CPU sum during the batch
was 1080 vs 240 ms and median summed end RSS 156323840 vs 149835776
bytes. Neither resource metric was a decision threshold. Only repeated
reads cleared the timing threshold. Keep this experiment separate
from shipped negotiation. Node still starts, and the candidate does
not establish startup, first-answer or live upgrade safety. Use the
base launcher and original manifest to return to local ownership.

## Private method inventory

At 6ebb3334 the path-only audit passed even though POST on the Tools
socket and the reverse cancellation path were absent from the listener
inventory. The new audit failed on both. It compares literal method
and path pairs from the three Rust and TypeScript peers, then checks
the opt-in inventory separately from the baseline search API.

```sh
python -m unittest discover -s scripts/perf
python -m scripts.perf.runtime_commands "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_tools_stack "$CARGO_TARGET_DIR/release/codeberg-d" agent/dist/web.js
python -m scripts.perf.runtime_paired_updates "$CARGO_TARGET_DIR/release/codeberg-d"
```

All 18 harness tests, private startup and cancellation, four combined
control variants and the three two-project command configurations passed.
Command completion still waited on paused Node. Literal discovery does
not cover dynamic routes or guarantee ownership. Keep the proxy. This
audit changes no code path or timing and can be reverted independently.

## Built command catalog

Claim on 925b68ca: the built-in commands from the prompt hook registry
can be captured at build time and matched against the packaged route
without maintaining a second set of labels or loading an agent at read
time. The parent had no command artifact. The new optional comparison
failed before the build change.

```sh
make agent-check
python -m scripts.perf.runtime_commands "$LAUNCHER" --root "$RELEASE_ROOT" --built-commands
```

Use a development launcher, current built agent and release daemon as
in the command fallback audit. The build emitted a 674-byte array of
three entries. Their complete values and order matched both projects
on both listeners with no catalog, with synthetic models and with
synthetic credentials. The harness also checked missing projects,
invalid saved choices and the paused-agent control. Changing one byte
in either of two disposable copies of the bundle and catalog caused
the corresponding digest check to fail.

The manifest records integrity information only. Node still serves
the route and may initialize a project on first lookup. Custom command
overrides remain local to their server. No runtime latency claim.
Use a previous matching build and omit the optional replay flag to
restore the old artifact set.

The agent and UI check passed with 2305 tests, 23 skips, 12 lint
tests and the existing Vite chunk warning. All 18 harness tests passed.

## Direct command reads

Parent 3eb89b99 exited before readiness on the additional option. Claim:
the built-in list can be served byte-for-byte without Node for known
projects while preserving proxy fallback. The first build borrowed the
socket directory after moving the path. Loading the catalog before
building the router fixed compilation.

```sh
make check
cargo build --release --locked --all-features --bin codeberg-d
python -m scripts.perf.runtime_command_reader "$CARGO_TARGET_DIR/release/codeberg-d"
python -m scripts.perf.runtime_commands "$LAUNCHER" --root "$RELEASE_ROOT" --built-commands
```

Three Linux replays matched default and explicit selections even after
replacing the snapshot on disk. A simulated pending deletion forced
proxying and the local route returned after the refusal. Unknown projects,
non-GETs, missing snapshots, symlinks, changed bytes, malformed JSON,
empty catalogs, duplicate triggers and unexpected fields all deferred
to an absent agent. The search port returned 404. Omitting the option
restored proxy behavior. An additional run checked missing, truncated
and duplicate digest arguments. No real project was deleted.

Rust formatting, Clippy and 187 tests passed with one platform skip.
All 18 harness tests and the three packaged fallback cases passed.
No launcher selection, custom overrides or timing claim. Still need
to measure skipped handler setup and the next submitted answer.

## Command completion cost

On 05415630 compare default proxy A to a scratch launcher B with the
verified snapshot. Require both first completion and 200 repeated
reads to improve beyond the maximum absolute A/A difference, with no
first-answer or save regression outside that spread. Use the same
Linux host, warm caches and tools as the packaged Tools trial. Each
launch uses a fresh citation fixture, Rust web listener and scripted
answer. Status in the samples means the first command request.

```sh
scratch=$(mktemp -d)
mkdir "$scratch/base" "$scratch/candidate"
git archive 05415630 launcher | tar -x -C "$scratch/base"
git archive 05415630 launcher VERSION Makefile Cargo.toml scripts/fetch-model.sh backend/Cargo.toml agent/package.json | tar -x -C "$scratch/candidate"
(cd "$scratch/base/launcher" && go build -o ../codeberg ./cmd/codeberg)
python -m scripts.perf.runtime_command_bench "$scratch/base/codeberg" --root "$RELEASE_ROOT"
patch="$PWD/docs/benchmarks/daemon-runtime/R3-5/commands/command.patch"
(cd "$scratch/candidate" && git apply --unidiff-zero "$patch" && make launcher-check)
(cd "$scratch/candidate/launcher" && go build -o ../codeberg ./cmd/codeberg)
python -m scripts.perf.runtime_command_bench "$scratch/base/codeberg" --root "$RELEASE_ROOT" --candidate "$scratch/candidate/codeberg"
```

Use the current built agent, web UI and release daemon. Parent
negotiation lacked the fields required by the new scratch test.
Candidate size lint, vet, tests and clean patch application passed.
All five candidates gave identical commands with Node suspended.
Five alternating [control](commands/baseline.json) and
[comparison](commands/comparison.json) pairs, medians in ms.

| Metric | Proxy | Direct | Paired change | Largest absolute control change |
|---|---:|---:|---:|---:|
| Browser handoff | 478.55 | 620.75 | +140.67 | 311.76 |
| First commands | 52.95 | 1.07 | −51.61 | 114.35 |
| Submit to text | 119.39 | 166.56 | +57.03 | 58.34 |
| Launch to text | 656.59 | 820.18 | +113.65 | 379.70 |
| Submit to saved | 159.84 | 207.52 | +60.67 | 51.62 |
| 200 reads | 166.44 | 75.05 | −90.29 | 87.32 |

**Do not select this build.** Only the batch cleared its improvement
threshold. Saving regressed outside control spread. Median summed batch
CPU was 160 vs 20 ms and end RSS 139968512 vs 135753728 bytes. Results
do not isolate deferred project setup. Keep the launcher patch as
reproduction evidence only and use the original development launcher.

## Command deferral

On 6fae1c03 use only the default development launcher in Rust web mode.
If an early command request shifts project setup out of the first turn,
delaying the request until after both turns should increase submit to
save beyond the maximum unchanged spread without a similar follow-up
increase. Use the preceding Linux release stack and fresh synthetic
citation homes. Validate streamed text against saved answers, distinct
run IDs, preserved first-turn history and command equality on both paths.

```sh
python -m scripts.perf.runtime_command_deferral "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_command_deferral "$LAUNCHER" --root "$RELEASE_ROOT" --defer
```

Five alternating [control](commands/deferral-control.json) and
[comparison](commands/deferral-comparison.json) pairs. Medians in ms.

| Metric | Early commands | Deferred | Paired change | Largest absolute control change |
|---|---:|---:|---:|---:|
| Submit to text | 178.94 | 198.21 | +38.15 | 174.93 |
| Submit to saved | 253.26 | 253.73 | +34.72 | 159.26 |
| Launch to text | 965.16 | 824.81 | −37.78 | 242.14 |
| Launch to saved | 1016.31 | 886.72 | −97.49 | 263.24 |
| Repeat text | 54.02 | 45.67 | −13.06 | 114.21 |
| Repeat saved | 95.09 | 80.87 | −17.66 | 148.53 |

Median cumulative CPU sum was 1380 vs 1320 ms and summed end RSS
140619776 vs 141709312 bytes. All 40 answers and 18 harness tests
passed. No shift exceeded the unchanged spread. This does not explain
the earlier regression or clear the gate. Retain proxy routing. The
replay is optional and changes no serving path.

## Commands with saved Knowledge

Repeat the command timing isolation on 72428446 with one synthetic
Knowledge finding and a real watched directory. The added option was
absent on the parent. Check for delayed watcher startup and first
submission costs outside the maximum absolute unchanged difference.

```sh
python -m scripts.perf.runtime_command_deferral "$LAUNCHER" --root "$RELEASE_ROOT" --populated
python -m scripts.perf.runtime_command_deferral "$LAUNCHER" --root "$RELEASE_ROOT" --populated --defer
```

Same Linux host, builds and procedure as the empty trial. Five alternating
[control](commands/populated-control.json) and
[comparison](commands/populated-comparison.json) pairs. Medians in ms.

| Metric | Early commands | Deferred | Paired change | Largest absolute control change |
|---|---:|---:|---:|---:|
| Submit to text | 146.23 | 229.63 | +81.43 | 69.68 |
| Submit to saved | 187.37 | 321.76 | +134.39 | 77.04 |
| Launch to text | 957.70 | 865.05 | −4.01 | 434.42 |
| Launch to saved | 1004.20 | 963.94 | −7.34 | 416.53 |
| Repeat text | 47.04 | 56.95 | +13.72 | 9.96 |
| Repeat saved | 81.14 | 88.18 | +17.72 | 29.75 |

All 15 early requests established the watch before submit. None of
the five deferred launches did. All ended with one live watch,
byte-identical findings and two verified answers. Median cumulative
CPU sums were 1410 vs 1370 ms and summed end RSS 141656064 vs 139771904
bytes. All 18 harness tests passed.

Keep direct commands gated. Every comparison pair regressed on first
save. First and repeat text also exceeded control variation. The watch
marker shows setup moved, but does not isolate its cost. Trace individual
startup steps before changing their order. Omit the fixture to roll back.

## Populated command setup

Parent cfb36512 produced no timing file, so the trace replay failed as
expected. Use the preceding populated fixture and a disposable copy of
the same Linux release stack. Apply only the existing
[learning trace](../R3-3/registry/learning.patch) to the copied sources.
Keep the original step order and collect durations only.

```sh
patch="$PWD/docs/benchmarks/daemon-runtime/R3-3/registry/learning.patch"
(cd "$TRACE" && git apply "$patch")
npm run typecheck --prefix "$TRACE/agent"
npm run build --prefix "$TRACE/agent"
python -m scripts.perf.runtime_command_deferral "$LAUNCHER" --root "$TRACE" --populated --trace-learning
python -m scripts.perf.runtime_command_deferral "$LAUNCHER" --root "$TRACE" --populated --trace-learning --defer
```

Five alternating [control](commands/trace-control.json) and
[comparison](commands/trace-comparison.json) pairs yielded 13 finite
intervals per launch. Medians in ms for the comparison follow.

| Interval | Early commands | Deferred |
|---|---:|---:|
| Knowledge refresh including source reconciliation | 33.21 | 28.74 |
| Layout | 3.87 | 3.81 |
| Queue reconciliation | 1.39 | 1.16 |
| Evaluation refresh | 1.15 | 1.11 |
| Final watcher synchronization | 1.03 | 0.95 |
| Sum of all steps per launch | 45.83 | 44.64 |

The scan also led both control groups at 28.96 and 29.38 ms.
All 40 answers, 20 unchanged findings, watcher checks, trace typecheck,
build and 18 harness tests passed. These intervals do not explain the
entire first-answer regression. Keep routing gated. Use the ordinary
bundle without the trace option to roll back.

## Commit-only freshness checks

Parent 623e5477. Knowledge refresh uses project paths, commits and file
observations. Branch names still belong in full repository versions.
Require two fewer Git invocations in every populated two-root launch,
above the maximum unchanged spread. Reject first submit or launch
regressions above that spread or the existing R0 limits.

Use the [populated Git fixture](../R3-3/registry/roots.md) on the same
Linux host. Build the parent and candidate agents separately and reuse
the same release daemon and development launcher. Both use the private
citation flag only for the disposable trial. Warm caches, no vectors,
fresh JSON homes, zero demo delay and five alternating pairs per run.

```sh
python -m scripts.perf.runtime_knowledge_empty "$LAUNCHER" --a "$A" --b "$A" --populated
python -m scripts.perf.runtime_knowledge_empty "$LAUNCHER" --a "$A" --b "$B" --populated
make agent-check
```

[Control](commands/commits-control.json) and
[comparison](commands/commits-comparison.json) medians follow.

| Metric | Parent | Candidate | Paired change | Largest absolute control change |
|---|---:|---:|---:|---:|
| Git calls | 8 | 6 | −2 | 0 |
| Submit to text (ms) | 243.47 | 213.13 | −58.97 | 57.19 |
| Launch to text (ms) | 1002.99 | 842.60 | −160.39 | 314.51 |
| Submit to saved (ms) | 308.37 | 245.07 | −67.50 | 63.80 |

All five pairs eliminated two calls. The twenty scripted answers passed
stream and save checks. Retain the process-count reduction only. The
latency samples vary widely. No CPU, memory or routing claim.

The new service test initially lacked a generator and skipped scans.
With it enabled, restoring the parent scan failed the provider assertion.
The parent Git helper also failed the branch exclusion check. All 26
focused tests passed, including two real commits and a dirty file.
Omit the web freshness provider to restore full lookups. Existing service
callers retain their repository provider and saved data needs no change.

The full agent and UI check passed with 2307 tests and 23 skipped,
12 lint tests and the existing Vite chunk warning. All 18 harness
tests passed.

## Populated command routing

On 05de832b, test whether commit-only refresh makes a direct first
command read faster than the proxy without slowing either answer.
Use the scratch launchers from [Command completion cost](#command-completion-cost)
with the current release tree on Linux. Both arms load the catalog
before submitting. Use five alternating pairs per run, warm caches
and isolated projects with a saved finding. Compare paired medians
with the largest absolute same-build difference for each metric.

```sh
python -m scripts.perf.runtime_command_deferral "$scratch/base/codeberg" --root "$RELEASE_ROOT" --populated
python -m scripts.perf.runtime_command_deferral "$scratch/base/codeberg" --root "$RELEASE_ROOT" --populated --candidate "$scratch/candidate/codeberg"
python -m unittest discover -s scripts/perf
```

[Control](commands/route-control.json) and
[comparison](commands/route-comparison.json) in milliseconds.

| Interval | Proxy | Direct | Paired change | Control spread |
|---|---:|---:|---:|---:|
| Commands | 66.12 | 1.26 | −64.86 | 169.53 |
| Submit to text | 139.03 | 212.97 | +73.94 | 48.90 |
| Submit to save | 176.55 | 247.26 | +89.11 | 53.57 |
| Launch to text | 783.16 | 740.04 | −27.20 | 598.22 |
| Launch to save | 819.34 | 787.12 | −33.15 | 587.22 |
| Follow-up text | 45.27 | 42.52 | +2.25 | 24.58 |
| Follow-up save | 70.49 | 76.42 | +7.64 | 20.14 |

The command improvement fell inside control variation and both first
submit intervals regressed beyond it. All fifteen proxy launches had a
watch before submit. All five direct launches deferred it. Median summed
CPU was 1090 vs 1110 ms and RSS 139784192 vs 141492224 bytes at the end
of the comparison. No resource claim. Keep the proxy and discard the
scratch launcher after testing.

The parent rejected the candidate option. All 18 harness tests and
40 streamed and saved answers passed. Each launch checked listener and
reader selection, the built catalog, one watch and the unchanged finding.
