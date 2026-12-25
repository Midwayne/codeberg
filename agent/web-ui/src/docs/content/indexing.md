Indexing runs locally in the background and follows file changes. When a file change is reported, Codeberg checks its contents even if its size and modification time stayed the same. You can chat while it runs.

## Search modes

| Mode | You get | Needs |
| --- | --- | --- |
| Semantic (default) | Meaning-based search plus everything below | An embedding model and index |
| Without embeddings | Exact text, files, symbols, outlines, call graph | `--no-vector` or `CODEBERG_VECTOR=false` |

A **chunk** is a piece of source with a path and line range. An **embedding** turns it into numbers; the **vector index** stores those for similarity search.

File outlines show top-level JavaScript and TypeScript arrow functions. To find a local arrow function, search its enclosing function with `grep`. JSON outlines keep valid top-level keys even when there is unfinished text after the object.

## How semantic search ranks results

`search_code` and `hybrid_search` take the 64 chunks closest in meaning, then reorder them 70% by similarity and 30% by exact query words. Identifiers are split, so `retryWithBackoff` matches "retry backoff". The reported `score` and `min_score` stay pure similarity. To find an exact name anywhere, use `grep` or `find_symbol`.

Use `path_glob` to narrow text and semantic searches. For example, `*.ts` matches at any depth, `/index.ts` matches only at the repository root, and `!tests/**` excludes the top-level tests directory.

::: diagram semantic-ranking
Toggle the keyword match: the chunk that uses both query words moves ahead of slightly closer neighbours. Scores are illustrative.
:::


## Start without an embedding model

```sh
codeberg --no-vector                     # this launch
codeberg config set CODEBERG_VECTOR=false # every launch
```

Semantic tools (`search_code`, `hybrid_search`, `search_bundle`) are removed. `grep`, `glob`, and `read_file` work at once; symbols, outlines, and graph tools arrive as parsing finishes. Routine indexing progress is hidden, but real failures still show **Retry**. Existing downloads and indexes are kept. To switch back, start with `codeberg --vector` or save `CODEBERG_VECTOR=true`.

::: details Upgrading to the Rust backend
Indexing now runs inside `codeberg-d`. Your project IDs, chats and learning data stay in place. The first run parses every project again and embeds every chunk again, which takes as long as a first index; remote Qdrant or pgvector collections from the previous version are replaced. Keep existing caches until you have checked the results. For a source install using Jina, set `ORT_DYLIB_PATH` to the ONNX Runtime shared library. Release packages include it.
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
- Unresolved: unknown receivers, function-value aliases, default imports, re-exports, dynamic dispatch, complex types. Go packages match by directory. Method lookup follows known base classes and stops at cycles.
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

Same names alone never link repositories; ambiguous providers stay unresolved. Results carry source and destination repository keys. Structural queries resolve relationships from the current project snapshot. External packages and service or RPC links are not inferred.
:::

## Choose an embedding model

New installs use **EmbeddingGemma 2** (text encoder, FP32). Existing choices are kept.

| Selection | Runtime | Needs |
| --- | --- | --- |
| `embeddinggemma-2-fp32-mlx` | MLX; default on Apple Silicon | Apple Silicon, Python 3.10+ |
| `embeddinggemma-2` | PyTorch; default elsewhere | Python 3.10+, CPU or CUDA |
| `jina-onnx` | ONNX Runtime | No Python; bundled in release packages, source installs need ONNX Runtime |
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

Jina ONNX embeds up to **512 tokens** per chunk. The tokenizer and model must be in the same directory.

## Read indexing progress

The startup project indexes at launch; others start on first use. The panel at the bottom left can be minimized.

::: flow Indexing stages
- Scan files — Codeberg reads eligible files and extracts symbols and sections. File tools and grep are available immediately.
- Search symbols — Outlines and graph queries work once parsing finishes.
- Embed chunks — When enabled, semantic search loads cached vectors and embeds new content. Vector search becomes available after the index is ready.
- Watch — Filesystem events trigger updates. A periodic scan also catches missed changes.
:::

On restart, Codeberg checks file contents and reuses saved symbols and graph data for unchanged files. This works with semantic search off. If the [project cache](/docs/storage) is missing or damaged, Codeberg parses the files again automatically.

::: details When indexing stops
The backend retries failed updates with a growing delay of up to a minute. **Retry** starts a new attempt. Check that the project folder exists, the model is available and any remote vector service is reachable. The launcher writes backend errors to `logs/daemon.log` under your Codeberg home.
:::

## What gets indexed

Recognized source, Markdown, and config files in each project. A few things are left out so one huge file cannot dominate:

| Content | Behavior |
| --- | --- |
| `.git`, `node_modules`, `vendor`, `.venv`, `__pycache__`, `.next`, `dist`, `build`, `target`, `.gradle`, `.idea`, `.terraform` | Skipped |
| Files over **1 MB** | Not chunked (generated code, bundles, dumps) |
| JSON, YAML, TOML with over 256 top-level keys | Indexed in 50-line windows |
| Unreadable or unrecognized files | Skipped |

Grep and file reads still reach skipped files outside skipped folders. Change the size limit with `CBERG_MAX_FILE_BYTES` (`0` for none), then restart Codeberg. Vendored code elsewhere, such as submodules in `third_party`, is indexed and can slow a cold index.

## Memory and storage

Idle embedding models unload after **300 seconds**; the next semantic query reloads them (a little slower). Set `CBERG_EMBED_IDLE_SECONDS` (`0` keeps them loaded, max `86400`).

By default, USearch runs in memory and Codeberg saves a local embedding cache. `qdrant` (`CBERG_VECTORDB_URL`) and `pgvector` (`CBERG_POSTGRES_URL`) need a reachable service and local sidecars, and send vectors off your machine. Deleting only indexes keeps chats and knowledge. See [Data and maintenance](/docs/storage).
