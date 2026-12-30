# Execution supervision experiments

## Startup probe

R4-2a · Parent `10b08df8` exercises the private Node entry from Python.
Check whether a Tokio parent can launch it with no inherited environment,
bound readiness before decoding, and reap it on both startup and shutdown
failures. A bad version, malformed or missing LF, unexpected output, hung
process or leaked sentinel must fail. The deadline is a safety limit for
the fixture, not a recommended production setting.

Run on Linux with the Rust toolchain, Node 24, Python 3 and psutil.

```sh
npm run build --prefix agent
cargo test --locked --release --all-features --example execution_probe
cargo build --locked --release --all-features --example execution_probe
python -m scripts.perf.runtime_execution_startup \
  "${CARGO_TARGET_DIR:-target}/release/examples/execution_probe" agent/dist/execution.js
make check
```

The standalone example accepts explicit paths to trusted executables only.
It starts one child for each invocation, with a fresh working directory and
demo mode. It never writes a prompt. The replay checks the packaged bundle
and disposable fault scripts. A sentinel in the parent must stay out of the
child, and raw diagnostics must stay out of probe output.

No daemon route, launcher, scheduler or public configuration changes.
Remove the example and replay to return to the Python-only checks. No
performance win inferred. The separate supervisor still needs to handle
contention, cancellation and bounded retries before any startup change.

The isolated checkout first lacked the walk configuration. Restoring it
exposed the missing handshake module. After implementation, all three
Rust example tests passed. The packaged entry and nine fault or control
fixtures returned their expected exit codes with no unreaped fixture PID.
Startup and exit each have a three-second deadline. `make check` passed
169 tests and skipped the macOS-only CoreML registration test on Linux.

## Shared readiness

R4-2b · Parent `af463d2d` supported only a single waiter. Run the startup
probe commands above. The replay now also uses `--race` to require two
concurrent callers to observe the same ready PID or failure. The owner
can retry a failed handshake once after both callers return. This is a
fixture budget. Neither waiter can trigger its own retry or send a prompt.

The new race replay first failed because the parent did not support the
mode. An initial shared cell passed concurrent startup but launched two
children when the first waiter left during readiness. The regression test
holds the worker before readiness and drops the first waiter after the
child records its launch. Retaining the startup task in the supervisor
reduced the count to one. Clippy flagged a large enum variant, so the ready
state now holds a boxed worker.

Expected launches per two-waiter replay are one on success and two after
a failed first attempt, including persistent failure. Each fixture checks
every recorded PID after shutdown. Revert the supervisor and race cases
to restore the single-waiter example. Active turns and cancellation after
dispatch still need a Rust replay. No change to the launcher or default
runtime and no latency or memory claim.

The launch counts matched all three cases. Both modes passed against the
Node 24 demo bundle. Four example tests passed. The repeated `make check`
passed 169 tests with macOS CoreML registration ignored on Linux.

## Cancel and reuse

R4-2c · Parent `f13beef6` rejected the new turn replay before dispatch.
Build the Rust example and Node entry as above, then run the following.

```sh
python -m scripts.perf.runtime_execution_turns \
  "${CARGO_TARGET_DIR:-target}/release/examples/execution_probe" agent/dist/execution.js
```

The Rust parent sends a scripted request, cancels it on the first event
and waits for a cancelled terminal frame. The same pipe must then produce
text, finish and complete a second turn. The fixture deadlines are three
and ten seconds. Each input and output line is limited to 64 KiB. Taking
the ready worker consumes the startup supervisor, so there is no path to
retry a dispatched prompt.

The rebuilt demo and nine disposable fixtures passed. The control recorded
one start, one cancel and one new start. Crash, wrong ID, oversized output,
incorrect status, EOF, missing finish and ignored cancellation stopped at
the expected command without restarting. The fixtures recorded no unreaped
children. Four example tests and the startup replay passed. `make check`
passed 169 tests with the macOS CoreML test ignored on Linux.

Revert this replay and frame extraction to return to the startup probe.
This checks transport only. It does not establish safe project admission,
journal persistence or an idle policy. No live dispatch or speed claim.

## Listener lifetime

R4-2d · Parent `f97f4187` observed the daemon exit only until health
checks finished. When Rust owned the public port, losing the listener
left Node serving an unreachable private socket. Require the launcher to
stop the agent, release the home and report failure. The default Node
listener must remain usable when its separate search daemon exits.

Build the launcher with Go 1.27.4 and use a matching disposable release
root with the daemon and agent built. Run on Linux with Python and psutil.

```sh
make launcher-check
make agent-check
python -m scripts.perf.runtime_execution_exit "$LAUNCHER" --root "$RELEASE_ROOT"
```

The initial harness encountered an already exited browser opener. Filter
children by executable and tolerate disappearance. The parent then timed
out after 20 seconds. The candidate uses the existing graceful termination
and forced-stop policy only when the failed daemon owned the browser port.
Three repeated runs passed, including an immediate restart on the same
home, removal of the private socket directory, a nonzero failure exit and
an HTTP response in the default Node configuration. Go lint, vet and tests
passed. No performance claim.

Revert the listener exit channel and teardown case together to restore
the previous behavior. This closes an existing lifecycle gap. The Rust
execution example still has no authority to launch real project work.
Live ownership is blocked on the R2 writer and R3 dispatcher gates.

The full agent check passed 2,274 tests with 23 skipped and a Vite chunk
size warning. Chromium opened the Environment guide before model or project
setup and displayed the recovery instructions in the listener section.

## Browser opener lifetime

R4-2e · Parent `de0a2f20`. An exited browser helper should disappear
while the launcher continues to serve the app. The existing readiness
goroutine now waits for the command to finish, even when it exits with
an error. The launcher still starts that goroutine asynchronously.

```sh
(cd launcher && go test ./internal/run -run TestBrowserOpenerIsReapedAfterExit -count=20)
make launcher-check
python -m scripts.perf.runtime_execution_exit "$LAUNCHER" --root "$RELEASE_ROOT"
```

On Linux, use the fixture opener in a temporary PATH. The parent left
its failed opener in the process table beyond two seconds. The candidate
passed all 20 repeats, size lint, vet, tests and listener failure cleanup.
For each listener mode, launch a fresh runtime_fixture home, request
sample.py and inspect the launcher's children with psutil 200 ms later.
Both parent samples held one zombie xdg-open. Both candidate samples
had only the daemon and Node beside the launcher.

This addresses future exits while the launcher is alive. It does not
reap children already inherited by init. No timing or memory claim.
Revert the Go command wait and its test to restore the earlier behavior.
