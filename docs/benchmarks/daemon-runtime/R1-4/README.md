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
