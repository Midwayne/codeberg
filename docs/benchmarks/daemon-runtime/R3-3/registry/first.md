# First citation and first answer

R3-3a16 · Parent `a450b553`. The [repeated-read result](integrated.md)
does not tell us what happens when the user opens a single source and
immediately submits a question. Measure the ordinary proxy and the
private reader on separate fresh homes. Both stacks start the agent.

## Criterion

Compare one explicit citation immediately after URL handoff and the next
demo answer on fresh homes. Require the paired citation reduction to exceed
both 10% of the proxy median and the maximum absolute same-build difference.
Reject if median paired submit-to-text regresses beyond the smaller of
the local control maximum and the R0-2a 184 ms limit. Apply the same rule
to launch-to-text with the R0-2a 687.84 ms limit. Require expected owner,
correct source and matching streamed and saved answer on every run.

## Decision

**Keep the launcher gate closed.** The first citation improved, but
the next answer took longer after submission in every pair. The 214.04 ms
median paired increase exceeded both the local 28.24 ms threshold and
the [R0-2a reference](../../R0-2a/unchanged/README.md) of 184 ms.
The launch-to-text difference stayed within control variation. This
workload cannot distinguish waiting on Node startup from initializing a
project handler or a project search router. Isolate those costs next.

| Metric in ms | Proxy median (range) | Private median (range) | Paired change | Largest absolute control difference |
|---|---:|---:|---:|---:|
| URL handoff | 583.00 (479.42–1057.95) | 693.39 (551.27–1019.10) | −16.24 | 327.35 |
| One citation | 176.78 (161.59–216.91) | 2.38 (1.11–13.31) | −163.47 | 73.43 |
| Submit to text | 135.43 (121.85–218.86) | 366.55 (263.72–482.73) | +214.04 | 28.24 |
| Launch to text | 975.92 (772.36–1355.07) | 1055.61 (816.18–1520.73) | −31.93 | 389.54 |
| Submit to verified save | 195.84 (168.08–267.52) | 422.13 (308.07–801.41) | +226.29 | 162.09 |

[Same-build samples](first-control.json) · [Comparison samples](first-comparison.json)

## Reproduce

Use the [integrated release environment](integrated.md#reproduce) with
the ordinary unpatched daemon, launcher and agent. Use fresh JSON homes
with two projects, no vectors, zero configured demo delay and warm OS
caches. Alternate AB and BA for five pairs. Measure from launcher invocation
to URL handoff, then request one explicit file before submitting a fixed
demo turn. Both agents load the same observer. Time the first nonempty
text delta on the HTTP stream. Verify the run identifier, two messages,
saved answer and returned text. The saved time includes verification.
These are API measurements without browser rendering.

```sh
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$RELEASE_ROOT" --control
python -m scripts.perf.runtime_citation_first "$LAUNCHER" --root "$RELEASE_ROOT"
```

Expecting the private reader on an unchanged proxy failed the owner
check. All 20 measured launches returned the correct file and persisted
the streamed answer. No conclusion for jobs, concurrent search, real
providers or idle cost. Remove the replay to revert. No launcher selection
or data migration took place.
