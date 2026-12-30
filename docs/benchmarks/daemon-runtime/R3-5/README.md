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
