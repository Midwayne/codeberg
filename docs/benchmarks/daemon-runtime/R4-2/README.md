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
