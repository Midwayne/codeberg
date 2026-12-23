# Multi-repo search

Codeberg indexes and searches **one or more** repositories from a single
`codeberg` session. Indexing stays on-demand — a directory is only indexed
once it is served, either as a browser project or with `--root`.

See the [HTTP API](../backend/docs/http.md) for repository-scoped tools.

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
records through the internal `CODEBERG_ROOTS` transport. The backend reads these records directly. Nothing is remembered between terminal runs;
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

`--no-index` makes a run session-only: the Rust backend runs in chunk-only mode —
no embedding model load, no vector index files under `~/.codeberg/index`. File
tools (`grep`, `read_file`, `list_dir`, …) and chat still work over the root;
**semantic search (`search_code`) is unavailable for that session**. Useful for
poking at a one-off directory (a scratch clone, someone else's repo you're
reviewing) without spending time embedding something you'll never open again.

## How search behaves across repos

Use `repos` to list the keys in a project. Pass `repo` to narrow a search.
Keep the key with the returned file path when following a hit into another
tool. Select the project through its scoped HTTP route.

The backend scans project roots in the background and excludes nested roots
from their parent's scan. It rebuilds the graph on startup, checks for edits
periodically and reuses cached embeddings. Chunk IDs may change across builds.
See [storage and upgrades](projects.md#storage-and-upgrades).
