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
