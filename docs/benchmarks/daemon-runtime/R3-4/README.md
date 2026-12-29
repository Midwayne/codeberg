# Local data and generation

Run from the repository root on Linux using the packaged launcher and
release tree. Every replay creates disposable project data. Both web
listeners still start Node. Worker counts refer to separate Rust
`codeberg-d --agent-worker` starts during the observed phases. They
exclude pre-launch migrations and do not count model calls.

## Worker tracing

Parent `07e8c65b`. Require one record per successful child start. Node 24.22.3
did not emit the diagnostics event used by the original trace. Even a
known child produced no trace file. Treat earlier zero counts based on
that channel alone as inconclusive. Other process counters are separate.

```sh
python -m unittest scripts.perf.test_runtime_trace
```

The synthetic preload now observes the child spawn event directly and
records only two allowlisted flags. The test launches stand-ins for both
flags, an unrelated command and another flag, and checks exact output
including omission of a private argument. Both listeners subsequently
recorded two worker starts across two SQLite projects. No latency claim.
Revert the preload, counter and control test together.
