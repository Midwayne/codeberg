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
