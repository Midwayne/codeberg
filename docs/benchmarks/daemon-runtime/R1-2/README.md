# R1-2 · Serve the built UI in Rust

**Question.** Can the Rust listener serve the compiled shell and documentation
before the agent accepts a request, while preserving the browser contract?

The R1-1c control (`550cb75d`) forwards all requests through the private
socket. The candidate serves public files from an explicit UI directory and
forwards API calls. Test the same bundle with no configured project or model.
Keep the launcher opt-in. The launcher still starts Node for API calls and
the embedded fallback page.

## Checks

Run the [standalone guide replay](../../../../scripts/perf/runtime_assets.py)
from a checkout with a built web UI, a release daemon, Python Playwright and
Chromium on PATH.

```sh
python -m scripts.perf.runtime_assets
```

The replay opens the model setup guide with the browser listener running
alone and follows a link to Getting started. It checks the HTML against the
built file, the search port for isolation and the unavailable API response.
The [asset tests](../../../../backend/src/web/assets_test.rs) exercise
cache policy, MIME types, stale assets, the canvas policy and path escapes.

For launcher integration compare first paint over five alternating pairs.
Use the same 90 × 51 JSON fixture as [R1-1](../R1-1/README.md). Treat
an absolute paired median paint regression over 33 ms (the repeat's median
absolute difference) as a reason to investigate. Retain the startup and
answer gates from that experiment. A single comparison cannot justify
changing the default.

## Launcher verification

Use Linux with psutil and the release launcher. Run
`python -m scripts.perf.runtime_shell "$LAUNCHER"` against the built checkout.
The [replay](../../../../scripts/perf/runtime_shell.py) suspends only its
disposable agent while reading docs from the default and overridden UI roots.
Both returned the correct index. The pre-change launcher timed out on the
default root. With an explicitly empty root and the agent running, the
embedded page still opened. Each case used a new home without a model.

Repeat the [paired command](../R1-1/README.md#launcher-opt-in-and-rollback)
with Rust mode wrappers for both builds, passing the R1-1c checkout as A
and the candidate checkout as B. The two builds used the same agent and
compiled UI. The isolated idle measurement continued on the host.
[Raw samples](samples.jsonl) · [Summary](summary.json)

| Milliseconds | Proxy median | Static median | Median paired change | Largest absolute change |
|---|---:|---:|---:|---:|
| HTML | 567.75 | 586.76 | −6.33 | 105.57 |
| First paint | 605.35 | 626.16 | +13.49 | 128.67 |
| First row | 1262.40 | 1297.14 | +44.92 | 221.43 |
| Launch to first text | 2025.83 | 2060.84 | +22.57 | 228.03 |
| Submit to first text | 446.50 | 427.50 | +10.90 | 49.40 |

All ten launches and twenty saved answers passed. The first paint change
was inside the 33 ms investigation limit. No speed improvement established.
Keep the listener opt-in. Setting `CODEBERG_WEB_RUNTIME=node` restores the
direct Node path, including its static file handling.
