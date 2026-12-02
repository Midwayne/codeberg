# Multi-repo search

Codeberg indexes and searches **one or more** repositories from a single
`codeberg` session. Indexing stays on-demand — a directory is only indexed
once it is served, either as a browser project or with `--root`.

For the design rationale and internals, see
[ADR 0004](../core/docs/adr/0004-multi-root-engine.md); for the wire protocols,
see [daemon/docs/ipc.md](../daemon/docs/ipc.md) and
[daemon/docs/http.md](../daemon/docs/http.md).

## Quick start

The usual path is the browser: put the repositories in one project directory
and choose **Add project**. Every repository inside is served together. From a
terminal:

```sh
codeberg ~/projects/api                                  # one directory
codeberg --root ~/projects/api,~/projects/frontend       # both, searched combined
codeberg ~/scratch --no-index                            # one-off: no vector index built
```

`codeberg <dir>` is shorthand for `codeberg --root <dir>`.

## Project selection

Structural search, references, hubs, and architecture also inspect all roots
selected together. Import-backed graph edges can cross those roots; returned
IDs and relative paths are qualified by repository keys. Select a `repo` for an
ambiguous trace start. Separately selected browser projects remain isolated.
See the [setup and language limits](../agent/web-ui/src/docs/content/indexing.md#follow-dependencies-across-repositories)
and the [all-language quality report](benchmarks/graph-quality/all-languages.md).

Normal startup restores the browser project catalog. With no saved projects,
Codeberg shows **Add a project to get started** and stays idle. Use **Add
project** to choose directories; deleting the last project returns to this state.

| Selection | Indexed |
| --- | --- |
| No directory arguments | Saved browser default, or no project |
| `--root /a,/b` | Exactly those directories |

Paths must not contain commas (no escape syntax). The launcher sends keyed
records through the internal `CODEBERG_ROOTS` transport. Neither the daemon nor
the C indexer splits comma lists. Nothing is remembered between terminal runs;
projects added in the browser are the lasting list.

### Repo keys

A repo's **key** is how it's addressed everywhere — the `repo` tool argument,
search results, the evidence ledger, source cards in the web UI. It defaults to
the directory's **basename**; if two roots in the same run share a basename
(e.g. two different checkouts named `api`), the second gets a short hash suffix
(`api-a1b2c3`) so keys stay unambiguous. The suffix is derived from the
absolute path, so the key stays stable across restarts.

## Modes

| Invocation | Roots served | Vector index built? |
|---|---|---|
| `codeberg <dir>` / `--root <dir>` | that directory (or comma-separated list) | yes, when embeddings are enabled |
| `--no-index` | same roots | **no** |
| `--no-vector` | same roots | **no** |

`codeberg config set CODEBERG_VECTOR=false` saves the mode without embeddings across launches. It omits
`search_code`, `hybrid_search`, and `search_bundle` while preserving exact-text,
file, symbol, and graph tools. Restart with `--vector` to enable embeddings for
one launch. See the [indexing guide](../agent/web-ui/src/docs/content/indexing.md#start-without-an-embedding-model).

### `--no-index`: leave no trace

`--no-index` makes a run session-only: the C engine runs in chunk-only mode —
no embedding model load, no vector index files under `~/.codeberg/index`. File
tools (`grep`, `read_file`, `list_dir`, …) and chat still work over the root;
**semantic search (`search_code`) is unavailable for that session**. Useful for
poking at a one-off directory (a scratch clone, someone else's repo you're
reviewing) without spending time embedding something you'll never open again.

## How search behaves across repos

- **No `repo` given** (with several roots): the query is embedded once
  and searched against every ready repo's index; hits are merged and ranked by
  score globally, then truncated to `k`. A repo still bootstrapping is skipped
  — you get partial results rather than an error.
- **`repo` given** (to `search_code`, `/search?repo=`, or file tools like
  `grep`/`read_file`): scoped to that one repo.
- **Single-repo runs** (one root): behave
  exactly as before — no `repo` argument needed anywhere, and results carry
  the repo key too (harmless; the UI only shows it when more than one repo is
  in play).

Chunk ids are **only unique within a repo** (each repo's chunk table starts
its own id sequence), so `(repo, id)` — not the bare id — is a hit's identity.
This matters if you're consuming the HTTP API directly.

## Startup and indexing

Several roots are all indexed **at daemon startup** (not lazily)
— a first cold index of several large repos back-to-back through one shared
embedder can take a while, so the wait scales with repo count on both sides:
the launcher and daemon both wait 5 minutes per repo with a 15-minute minimum;
the daemon's default is capped at 60 minutes. `CODEBERG_HEALTH_TIMEOUT` overrides
both waits for an unusually large cold index. A repo that already has a warm
index (from a prior run) starts in seconds regardless of how
many other repos are in the set —
bootstrap only re-chunks/re-embeds what changed per repo, same as single-repo
mode.

Live per-repo progress is prefixed in the terminal/log
(`cberg-index[api]: embedded 340/512 chunks…`), and the startup
line lists every repo key it's bringing up.

## Architecture (implementation notes)

- **Launcher** (`launcher/internal/registry`): resolves `--root` directories
  and derives repo keys; `launcher/internal/config` encodes the root set as
  `CODEBERG_ROOTS` (`key\tpath` records) for the daemon.
- **C engine** (`core/cmd/cberg-index`): one process serves N roots. A single
  `cberg_engine` owns the shared ONNX embedder (every call serialized through
  one lock) and the IPC socket; each root gets its own `cberg_repo` — chunk
  table, Merkle manifest, filesystem watcher, and vector index, on the
  **unchanged** per-root on-disk layout (`<base>.<roothash>` +
  `.chunks`/`.manifest`). See [ADR 0004](../core/docs/adr/0004-multi-root-engine.md).
- **IPC protocol v2** (`daemon/docs/ipc.md`): `status` reports per-repo
  readiness; `search` takes an optional repo field; results carry a `repo` key.
- **Daemon** (`daemon/internal/{config,workspace,tools}`): `workspace.rootFor`
  resolves the `repo` argument tools already accepted (previously ignored); a
  new `repos` tool lists the served repositories; `/health` and `/search`
  surface the same per-repo/repo-scoped data over HTTP
  (`daemon/docs/http.md`).
- **Agent/web UI**: `search_code` gained an optional `repo` arg; the evidence
  ledger and CLI/web source rendering key on `(repo, id)` and show a `[repo]`
  prefix once more than one repo is in play.

## Limitations

- Embedding deduplication (identical function bodies reusing one vector) is
  per-repo, not cross-repo — the same snippet in two repos embeds twice.
- A crashed/restarted `cberg-index` process re-bootstraps every served repo
  (warm, so cheap); searches during that window return partial results from
  whichever repos are already ready again.
- `clean-index` still prunes *all* cached per-directory index sets at once
  (it can't single out one root); the next run against any given root simply
  rebuilds it.
