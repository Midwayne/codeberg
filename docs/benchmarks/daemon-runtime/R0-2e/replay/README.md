# R0-2e · Failure replay

[Result](results.json) · [Plan](../../../../daemon-runtime-plan.md)

Can a user reconnect without duplicating a run or losing acknowledged
events? Use the [Linux launch setup](../../R0-2a/unchanged/README.md) plus
psutil. Run from the repository root with the matching SQLite migration
bundle and release worker. Application revision `7805830c`. The same host,
versions and build flags as R0-2a were used. These are correctness checks.

```sh
python -m scripts.perf.runtime_faults "$LAUNCHER"
```

Only synthetic homes are used. The test preload targets one fixture file
and a single catalog URL. It is absent from normal launcher environments.

- Simulate ENOSPC when opening a temporary chat write. Expect 500 and
  unchanged bytes. Delay one read by 150 ms and compare its full contents.
  Delay catalog fetch by 1.8 s to exercise the existing 1.5 s cached
  fallback. Each fault must trigger exactly once and complete within 5 s.
- Close one incomplete submission before admission. Submit a separate
  scripted turn with 4 ms per delay unit, disconnect at the first text
  delta and resume by event count. Restart the launcher and compare the
  whole journal with the concatenated prefix and suffix. Require exactly
  one run across both submissions.
- Convert a second fixture to SQLite offline. Terminate only the idle
  worker under that launcher with the fixture as its working directory.
  Require the next read to return identical summaries and no JSON fallback.

The first preload expected CODEBERG_HOME during the Node version probe.
Using the launcher's isolated HOME as fallback fixed the probe. The live
fault and original trace replays passed. These simulations do not fill a
real disk, interrupt an in-flight SQLite commit or measure performance.
Revert the script change to remove the replay. Next freeze the HTTP and
worker contracts.
