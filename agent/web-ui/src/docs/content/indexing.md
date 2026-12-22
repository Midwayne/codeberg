Indexing runs locally in the background and follows file changes. You can chat while it runs.

## Search modes

| Mode | You get | Needs |
| --- | --- | --- |
| Semantic (default) | Meaning-based search plus everything below | An embedding model and index |
| Without embeddings | Exact text, files, symbols, outlines, call graph | `--no-vector` or `CODEBERG_VECTOR=false` |

A **chunk** is a piece of source with a path and line range. An **embedding** turns it into numbers; the **vector index** stores those for similarity search.

## How semantic search ranks results

`search_code` and `hybrid_search` take the 64 chunks closest in meaning, then reorder them 70% by similarity and 30% by exact query words. Identifiers are split, so `retryWithBackoff` matches "retry backoff". The reported `score` and `min_score` stay pure similarity. To find an exact name anywhere, use `grep` or `find_symbol`.

::: diagram semantic-ranking
Toggle the keyword match: the chunk that uses both query words moves ahead of slightly closer neighbours. Scores are illustrative.
:::


## Start without an embedding model

```sh
codeberg --no-vector                     # this launch
codeberg config set CODEBERG_VECTOR=false # every launch
```

Semantic tools (`search_code`, `hybrid_search`, `search_bundle`) are removed. `grep`, `glob`, and `read_file` work at once; symbols, outlines, and graph tools arrive as parsing finishes. Routine indexing progress is hidden, but real failures still show **Retry**. Existing downloads and indexes are kept. To switch back, start with `codeberg --vector` or save `CODEBERG_VECTOR=true`.

::: details Jina ONNX in a source install
The launcher checks whether the indexer supports ONNX and rebuilds it when needed. macOS can install ONNX Runtime with Homebrew; on Linux, install it and export `ONNXRUNTIME_ROOT` to its prefix before restarting. If ONNX is still missing, Codeberg starts without semantic search and prints steps; `codeberg build --vector --embedding jina-onnx` shows the error.
:::

::: details Try the Rust backend from source
With Rust, a C/C++ compiler and the source launcher installed, run `make build-rust` in the checkout. Start that launcher with `CODEBERG_BACKEND=rust CODEBERG_HOME="$(mktemp -d)" codeberg --no-vector`. The temporary home keeps your usual projects separate. Graph results and pipeline options can differ in this preview. See `backend/README.md` in the checkout for dependencies, semantic search and compatibility checks.
:::

## Follow callers and references

The graph tracks calls, imports, inheritance, and type members in **Go, TypeScript, JavaScript, C, Python, Java, Kotlin, Rust, and Ruby**. Markdown, YAML, TOML, and JSON are searchable but have no graph. No embedding model is needed.

Ask "Who calls this function?" or "Where is this symbol used?" The agent uses `trace_path` and `find_references`; see [Reference tools](/docs/tools#inspect-symbol-usage).

Results are partial: this is syntax analysis, not a compiler. Verify the source before relying on it.

::: details Resolution rules and blind spots
- Go, TypeScript, and JavaScript use local scope, known receiver types, and import aliases. Callbacks and type-name uses also count.
- C and Python check local function scopes and plain parameters; a local class beats a same-name import.
- Java, Kotlin, Rust, and Ruby match receivers by name and can return several same-name methods.
- Relative imports resolve from the importing file, including directory entrypoints and `.js` specifiers for TypeScript source.
- Unresolved: unknown receivers, function-value aliases, default imports, re-exports, dynamic dispatch, complex types. Go packages match by directory. Method inheritance follows same-file class chains up to eight levels.
- Confidence is a heuristic, not a probability. Text matches can include declarations and comments.
- After a graph format upgrade, the first launch rebuilds the graph from source.
:::

## Follow dependencies across repositories

Put the repositories in one project directory and add it; their graphs are joined. See [Repositories in a project](/docs/projects#repositories-in-a-project). From a terminal:

```sh
codeberg --root "$HOME/projects/api,$HOME/projects/storage" --no-vector
```

Separate projects never share a graph. Graph tools search every configured root; set `repo` to pick a starting symbol, and ambiguous names across repositories require it.

::: details How each language links across repositories
| Language | Evidence |
| --- | --- |
| Go | Root `go.mod` module path and package directory |
| TypeScript / JavaScript | Relative paths, or root `package.json` name with an `exports`, `module`, `main`, or `types` entry. Exact subpaths work; patterns and complex conditions may not. |
| C | Explicit include paths to indexed files |
| Python | Dotted module to `.py` or `__init__.py` under a root or its `src`; runtime `sys.path` is not inferred |
| Java / Kotlin | Declared package and a uniquely named type or function |
| Rust | Root `Cargo.toml` name, `src/lib.rs` or module files, simple `use` paths. Renames, grouped uses, re-exports may stay unresolved. |
| Ruby | Explicit relative `require` |

Same names alone never link repositories; ambiguous providers stay unresolved. Results carry source and destination repository keys. The joined graph is a cached view built on the first structural query and refreshed after updates; it uses extra memory. External packages and service or RPC links are not inferred.
:::

## Choose an embedding model

New installs use **EmbeddingGemma 2** (text encoder, FP32). Existing choices are kept.

| Selection | Runtime | Needs |
| --- | --- | --- |
| `embeddinggemma-2-fp32-mlx` | MLX; default on Apple Silicon | Apple Silicon, Python 3.10+ |
| `embeddinggemma-2` | PyTorch; default elsewhere | Python 3.10+, CPU or CUDA |
| `jina-onnx` | ONNX Runtime | Source install; no Python |
| `qwen3-fp16-mlx`, `qwen3-fp16-llama` | MLX or llama.cpp | Managed Python, or `llama-server` |

```sh
codeberg --embedding embeddinggemma-2                         # this launch
codeberg config set CODEBERG_EMBEDDING_MODEL=embeddinggemma-2 # default
```

Stop Codeberg before switching. Each model keeps its own index, so switching back reuses it; first use builds a new one.

## EmbeddingGemma setup

First setup downloads dependencies and weights (network and several GB of disk); after that it runs from local files. It needs neither ONNX nor `llama-server`.

::: details Runtimes and model limits
| Selection | Runtime under Codeberg home |
| --- | --- |
| Sentence Transformers | `embeddinggemma-venv`, model in `models/embeddinggemma-2` |
| MLX | `embeddinggemma-mlx-venv`, converted FP32 text model |

A saved `embeddinggemma-2` choice stays on Sentence Transformers until you change it. Both use the 270M encoder, 768-dimension vectors, and an 8,192-token input limit; longer input is truncated. FP16 and image, audio, or video indexing are not supported. See [Google's model card](https://huggingface.co/google/embeddinggemma-2).
:::

## Jina input limit

Jina ONNX embeds the first **512 tokens** (about 2 KB) of each chunk. Indexes built before November 2026 used 256 tokens and keep those vectors for unchanged chunks. To re-embed everything, delete the project's indexed files and add it again ([Free up space](/docs/storage#free-up-space)); expect a full pass about 20% slower.

## Read indexing progress

The startup project indexes at launch; others start on first use. The panel at the bottom left can be minimized.

::: flow Indexing stages
- Scan files — Read, parse, and chunk every file on all CPU cores. The panel shows **Scanning files** with a file count; the chunk total is not known yet.
- Ready for search — Chunks, symbols, calls, and imports are stored. Symbol, graph, and text search answer from here.
- Embed chunks — With semantic search on, embed each chunk in the background. The panel shows **Indexing chunks** with counts such as **1,500 / 2,600**; semantic results fill in as batches land.
- Watch — Stay ready and re-index only the files that change.
:::

Counts are per stage, not a whole-project percentage. **Building graph** appears only when a saved graph has to be rebuilt. Chat, grep, and file tools work immediately; index-only tools say preparation is in progress until scanning finishes.

Embedding is the slow stage: a large project can take several minutes, or much longer on CPU only. Edits you save during it are still indexed. The index is saved once embedding finishes, so if you stop Codeberg before then, the next start scans and embeds the project again.

::: details When the indexer stops
- A dropped status check keeps the last progress and retries; repeated failures show a warning until the connection returns.
- After three stops in a row, the panel shows the reason and log path. Codeberg keeps restarting it with a growing delay up to 30 seconds.
- **Retry** restarts it immediately. A long embedding batch alone does not need it.
- If the directory is gone or the indexer stays unreachable, read `projects/<id>/logs/indexer.log`, fix the cause, then **Retry**. See [Troubleshooting](/docs/troubleshooting#indexing-stays-pending-or-fails).
:::

## What gets indexed

Recognized source, Markdown, and config files in each project. A few things are left out so one huge file cannot dominate:

| Content | Behavior |
| --- | --- |
| `.git`, `node_modules`, `vendor`, `.venv`, `__pycache__`, `.next`, `dist`, `build`, `target`, `.gradle`, `.idea`, `.terraform` | Skipped |
| Files over **1 MB** | Not chunked (generated code, bundles, dumps) |
| JSON, YAML, TOML with over 256 top-level keys | Indexed in 50-line windows |
| Unreadable or unrecognized files | Skipped |

Skips are logged in `projects/<id>/logs/indexer.log`. Grep and file reads still reach skipped files outside skipped folders. Change the size limit with `CBERG_MAX_FILE_BYTES` (`0` for none), then delete the index and re-add the project. Vendored code elsewhere, such as submodules in `third_party`, is indexed and can slow a cold index.

## Memory and storage

Idle embedding models unload after **300 seconds**; the next semantic query reloads them (a little slower). Set `CBERG_EMBED_IDLE_SECONDS` (`0` keeps them loaded, max `86400`).

Indexes are local `usearch` files by default. `qdrant` (`CBERG_VECTORDB_URL`) and `pgvector` (`CBERG_POSTGRES_URL`) need a reachable service and local sidecars, and send vectors off your machine. Deleting only indexes keeps chats and knowledge. See [Data and maintenance](/docs/storage).
