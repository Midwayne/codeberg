# R1-3 · Local project reads

The launcher negotiates local project reads only with a version 1 agent
manifest, version 1 daemon project capability and the exact default local
daemon URL for the configured port. A different service URL or missing
project capability keeps project requests with Node. Worker opt-out is
independent. Direct Node mode remains the default.

## Replay

Build the release daemon, Go launcher, agent and UI. Run these checks on
Linux with psutil and temporary homes. The scripts select Rust via the
temporary config. Pass a launcher built outside a packaged installation.

```sh
python -m scripts.perf.runtime_projects "$LAUNCHER"
python -m scripts.perf.runtime_shell "$LAUNCHER"
```

The [project replay](../../../../scripts/perf/runtime_projects.py) checks
concurrent selections with the same chat ID, pauses its disposable Node
child to verify independent status and catalog reads, then exercises add,
rename, retry and index-only deletion. A new project created directly on
the search API is selectable without refreshing the browser catalog. A
restart preserves the result. A live legacy lock delays the move and
browser handoff until release.

The [agent tests](../../../../agent/src/web/projects/request.test.ts) cover
stalls and dropped connections. [Catalog tests](../../../../agent/src/web/projects/catalog.test.ts)
verify the last-known list during service disruption. The browser and
rollback replays passed. One separate shell check exited before handoff.
Nine immediate retries passed without reproducing it. Its cause is unknown.
The harness now preserves an early exit instead of masking it as a shutdown
failure. Keep this open before rollout.

## Timing

Use the [paired launch command](../R1-1/README.md#launcher-opt-in-and-rollback)
with both wrappers selecting Rust. Compare the R1-2b launcher (A) against
the negotiating launcher (B), using the same new release daemon and agent.
Both modes ran alongside the isolated idle measurement. The trial covered
five pairs of 90 JSON chats × 51 inputs. All ten launches and twenty answers
passed. [Samples](samples.jsonl) · [Summary](summary.json)

| Milliseconds | Forwarded median | Local median | Median paired change | Largest absolute change |
|---|---:|---:|---:|---:|
| First paint | 696.83 | 770.78 | −62.34 | 272.94 |
| First saved row | 1350.77 | 1521.10 | +91.54 | 346.29 |
| Launch to first text | 2162.03 | 2298.20 | +151.45 | 637.69 |
| Submit to first text | 479.30 | 418.80 | −71.50 | 180.20 |

The startup deltas are inside the earlier variation. No performance gain
claimed. Roll back by setting `CODEBERG_WEB_RUNTIME=node` and restarting.
