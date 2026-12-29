# Resource monitoring and usage

## Collector handoff

Parent `adb25126`. A failed registration with a replacement daemon should
select the local worker until the next successful probe. A delayed failure
from an earlier registration must not start another worker.

```sh
make agent-check
python -m scripts.perf.runtime_collector "$LAUNCHER" --root "$RELEASE_ROOT"
```

Use the [release setup](../R0-2a/unchanged/README.md). In a disposable
home, the Node preload changes the reported PID on the first daemon
snapshot and rejects only the second registration. The daemon and local
worker are real. The parent started a worker but continued returning daemon
samples. The packaged test timed out waiting for a worker ID. The unit
test also caught an empty worker response after the late read failure.
An initial test used an ES2024 promise helper. Replaced it with an ES2022
promise for the agent type check.

The client now tracks the registration that issued a read. Only a failure
of the current registration activates fallback. Retry a superseded read
once. Preserve the existing 30-second registration retry. The daemon's
own process-wide sampler may keep running during a client outage.
This does not prove a reduction in idle CPU or memory.

The first isolated test checkout lacked the launcher's backend marker.
With the release layout restored, both listeners returned a stable worker
ID during fallback and the original daemon collector ID after the real
30-second retry. Five focused monitor tests and 14 harness tests passed.
Revert the client, regression and guide together. No stored data changed.

`make agent-check` passed with 2,261 tests, 23 skips and Vite bundle
warnings. The tested web agent bundle matched the build byte for byte.
The new storage guidance rendered in Chromium before project or model setup.
