# First upgrade and restart

On parent `227589fe` expect the first launch to read the legacy checkpoint
once, followed by zero reads for verified JSON and one for SQLite. Require
the original three messages and identical recovered records on restart.
Measure both listeners on the same release without changing live ownership.

Use the [release setup](../../R0-2a/unchanged/README.md) with both arms
on the same parent application. Linux 6.18.64, AMD EPYC 9V74, two CPU
quota, 8 GiB, Node 24.22.3, Go 1.27.4 and Rust 1.101.0.

```sh
python -m scripts.perf.runtime_restarts "$LAUNCHER" --root "$RELEASE_ROOT" > results.jsonl
```

Five alternating pairs per store. A uses Node directly and B uses the
opt-in proxy. Each arm starts from a fresh interrupted seed, then reopens
that exact home in a new process. OS caches are uncontrolled. Time from
launcher setup through the list, project isolation checks and chat API
response. Exclude fixture conversion, port verification and shutdown.
The preload counts attempts to read the seed checkpoint. This measures
instrumented API startup, including Node recovery in both arms. Browser
paint and the offline selector are outside this window.

| Store and launch | A median ms | B median ms | Paired B−A median ms | Max absolute difference ms |
|---|---:|---:|---:|---:|
| JSON upgrade | 720.35 | 662.82 | −56.11 | 406.07 |
| JSON restart | 623.31 | 589.60 | +1.83 | 208.77 |
| SQLite upgrade | 701.08 | 661.06 | −10.11 | 183.75 |
| SQLite restart | 719.99 | 650.96 | −63.44 | 162.28 |

A control expecting a verified legacy snapshot failed at the first read.
All 40 launches passed with the predicted reads. Exact recovered records,
including timestamps, survived restart. The [samples](results.jsonl)
show large variation. No ownership or performance conclusion follows
from changing listeners while both use the same recovery owner.
