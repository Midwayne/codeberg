# Empty setup ownership

[Raw paired observations](empty.jsonl) · [Browser contract](../../../../backend/docs/http.md#empty-setup-in-the-rust-listener)

Can a fresh home answer the first setup request without waiting for
the private agent? The forwarding launcher timed out after two seconds
with Node suspended. All five candidate launches served the same response
again under suspension. The agent stays running in both variants.

## Reproduce

Use the Linux release setup from [R0-2a](../R0-2a/unchanged/README.md).
Use the same R1-4c1 daemon and R1-4b agent for both Rust listener launches.
A uses the launcher at `1c919d81` (unchanged since R1-3d), B adds setup
negotiation. Use fresh homes, vectors off and uncontrolled OS caches.

```sh
python -m scripts.perf.runtime_empty_setup "$A" "$B" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_setup "$B" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_rollout "$B" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_shell "$B" --root "$RELEASE_ROOT"
```

The harness alternates order for five pairs. Launch starts before creating
the launcher process and ends with the first decoded setup response.
Read starts after the browser opener reports the URL. Neither timing
includes the second request with Node paused.

| Milliseconds | A median | B median | Paired median change | Paired range |
| --- | ---: | ---: | ---: | ---: |
| First setup read | 5.116 | 0.963 | −4.153 | −13.040 to −2.566 |
| Launch through setup | 540.430 | 409.140 | −129.438 | −285.622 to −8.239 |

All ten launches passed. The sample measures one local request and
does not establish a first-paint or first-answer improvement. The
five-state replay also passed with the older daemon lacking this flag.
An explicit model still required credentials. The shell and rollback
checks passed, including the saved answer and resume cursor.
Keep the default listener unchanged. Set `CODEBERG_WEB_RUNTIME=node`
and restart to disable all local browser routes.

## Configured model choices

The direct Node listener at `4f0c152a` returned a provider-filtered catalog
and three responses after external settings edits. Capture these cases
without sending a prompt or using local credentials.

```sh
python -m scripts.perf.runtime_model_cases "$B" --root "$RELEASE_ROOT" > "$TEMP_CASES"
diff -u backend/tests/fixtures/model-settings.json "$TEMP_CASES"
cargo test --locked --release --all-features --test model_settings
```

The replay keeps the two unchanged arrays once and compares the entire
reconstructed response in Rust. Two entries share a wire name and differ
in effort support. Cases include legacy selections, disabled roles, a
missing provider, decision defaults, explicit null and unknown saved
fields. The first checkpoint exercises resolution only. The browser
continues using the agent until file freshness and admission are verified.

## Configured launcher replay

The Rust opt-in selects local catalog reads only with a matching local
project service, version 1 support in the daemon and a digest-verified
agent advertising version 1. The launcher owns the private directory
and removes the snapshot at shutdown. The browser URL stays unchanged.

```sh
python -m scripts.perf.runtime_catalog "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_setup "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_rollout "$LAUNCHER" --root "$RELEASE_ROOT"
```

Use the same disposable fixture as the direct capture. Wait for private
publication, suspend the agent, check setup and compare all three full
model responses. Resume the agent before testing malformed settings,
changed YAML, an explicit settings save and directory cleanup.

The previous launcher failed the publication check. The negotiating
launcher passed it and all three commands, plus the project replay.

### First configured model read

```sh
python -m scripts.perf.runtime_catalog_pairs "$A" "$B" --root "$RELEASE_ROOT"
```

A uses the launcher at `0f383ca8`. B adds catalog negotiation. Both
use the same Rust listener and release artifacts. Each launch starts
with a new configured project. Time from launch through setup and the
first model read, and separately the model request itself. Alternate
order for five pairs. Verify that every pair returns identical JSON.

| Model GET in ms | A median | B median | Median paired change | Paired range |
| --- | ---: | ---: | ---: | ---: |
| [Existing project handler](catalog.jsonl) | 58.454 | 0.554 | −57.619 | −69.311 to −49.552 |
| [Early TypeScript dispatch](early-dispatch.jsonl) | 2.532 | 0.510 | −2.016 | −2.210 to −0.859 |

For the second run only, in a disposable build, pass a model read callback
from the project server to the router. Call `modelSettings.current()`
for GET immediately after project and deletion checks, before building
the handler. Use this bundle on both sides. All twenty launches passed.

Most of the difference disappears when TypeScript skips project startup.
The first request can defer that work to another route. Launch through
the read varied by up to 363 ms within pairs. These samples establish
neither a page-load nor a first-answer improvement. Keep Rust opt-in.

## Model save contract

```sh
python -m scripts.perf.runtime_model_writes "$LAUNCHER" --root "$RELEASE_ROOT"
```

At `11c6248a`, the direct and Rust-fronted launches both used the agent
writer. In separate disposable homes the replay saved four optional
roles concurrently while sampling the file for complete JSON and a
private extension. It verified final selections, file permissions,
preservation of nested fields and unchanged bytes after invalid effort
and malformed-file failures. Manual repair, explicit reset and a direct
Node restart preserved the same public and private results in both runs.
Observation cannot prove crash durability. Test the commit path separately.

## Negotiated settings writes

Run the save contract again with the version-matched launcher, agent and
daemon. Use a separate replay to interrupt a pending client's next save.

```sh
python -m scripts.perf.runtime_writer_failure "$LAUNCHER" --root "$RELEASE_ROOT"
```

The launcher at `a92bd67c` could not supply a private writer. With both
writer versions enabled, the new launcher sent the same option to each
process. Initial save, concurrent edits and repair matched direct Node.
Disconnecting the disposable writer returned HTTP 503 without changing
the last commit. A Node restart read the committed selections and saved
another change. The configured read, setup and rollback replays passed.
No performance claim. Keep the listener opt-in. To roll back, stop the
launcher and restart with `CODEBERG_WEB_RUNTIME=node`.
