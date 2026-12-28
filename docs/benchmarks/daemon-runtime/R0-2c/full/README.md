# R0-2c · Full idle baseline

[390 samples](samples.jsonl) · [Per-process totals](summary.json) · [Harness and caveats](../smoke/README.md)

The original launcher, Rust search process and Node server remained alive
through three ten-minute phases. The application used 1.47 CPU seconds
with the Codeberg tab closed. Chromium stayed open on a blank tab.

| Phase | Seconds | App CPU seconds | App voluntary switches | App peak RSS, MiB | App final RSS, MiB | Chromium CPU seconds |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Visible | 600.062 | 1.82 | 5744 | 112.7 | 106.9 | 5.45 |
| Hidden | 600.017 | 1.23 | 2982 | 107.4 | 99.9 | 0.95 |
| Closed | 600.025 | 1.47 | 3037 | 100.0 | 98.5 | 0.82 |
| Busy | 7.257 | 0.46 | 4410 | 135.7 | 135.7 | 0.01 |

The scheduled job was due while two synthetic requests overlapped for
5,679 ms. Its journal appeared 4,945 ms late. All three finished.
This measures admission delay including polling and writer contention.
Separate queue recovery and worker readiness still need instrumentation.

## Reproduce

Use the [R0-2a release build](../../R0-2a/unchanged/README.md) at
`d01254b0` without ONNX and the harness at `26365f81`.

```sh
python -m scripts.perf.runtime_idle "$LAUNCHER" --root "$RELEASE_ROOT" --out "$NEW_DIRECTORY"
```

The first attempt stopped during the closed phase. These files contain
only the complete retry. Builds and tests shared the Linux host during
sampling. Voluntary switches approximate wakeups and RSS can include
shared pages more than once. This single baseline supports no speed claim.
