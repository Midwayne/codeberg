# Unified Rust backend

One Cargo workspace builds `codeberg-d`, a loopback HTTP server and standalone
browser runtime. It parses files, maintains the graph, watches for edits,
answers tool requests in process, and executes chat turns, tools, and learning
tasks natively with zero Node.js runtime dependency. The launcher uses this
binary for both source checkouts and prebuilt installations. See the
[HTTP API](docs/http.md) for endpoints and standalone listener details.

## Where to make a change

Start at [main.rs](src/main.rs) for process startup or [lib.rs](src/lib.rs)
for the public Rust API. Each directory has a `mod.rs` that defines its entry
points and shared types.

| Task | Start here | Related code |
| --- | --- | --- |
| Add a tool | [Schema](src/api/tools.json) and [dispatch](src/api/tools.rs) | [Validation](src/api/arguments.rs) and [HTTP routes](src/api/mod.rs) |
| Change standalone browser routes or native execution | [Runtime router](src/web/runtime/router.rs) and [hub](src/web/runtime/hub.rs) | [Native executor](src/web/runtime/native_exec/executor.rs), [config](src/web/runtime/config.rs) and [assets](src/web/assets.rs) |
| Change project setup | [Catalog](src/projects/mod.rs) and [startup](src/projects/startup.rs) | [Root discovery](src/projects/discovery.rs), [mutations](src/projects/mutations.rs) and [routing](src/projects/routes.rs) |
| Change a file or Git tool | [Workspace](src/workspace/mod.rs) | [Path safety](src/workspace/files.rs), [grep and glob](src/workspace/scan.rs), [Git](src/workspace/git.rs) and [pipelines](src/workspace/pipeline/mod.rs) |
| Add a language or document type | [Parser selection](src/index/parsing/mod.rs) | [Code definitions](src/index/parsing/code.rs) and [document sections](src/index/parsing/sections.rs) |
| Debug stale results | [Watcher](src/index/watch.rs) and [refresh](src/index/refresh.rs) | [Snapshot types](src/index/mod.rs) and [symbol lookup](src/index/symbols.rs) |
| Trace a graph edge | [Graph queries](src/index/graph/mod.rs) | [Imports](src/index/graph/imports.rs), [name resolution](src/index/graph/resolve.rs) and [change impact](src/index/graph/changes.rs) |
| Adjust search results | [Search](src/index/search/mod.rs) | [Ranking](src/index/search/rank.rs) and [hybrid search](src/index/search/hybrid.rs) |
| Change vector storage | [USearch and provider selection](src/index/vectors/mod.rs) | [Remote namespaces](src/index/vectors/remote.rs), [Qdrant](src/index/vectors/qdrant.rs) and [pgvector](src/index/vectors/pgvector.rs) |
| Change embedding inference | [Embedding lifecycle](src/embeddings/mod.rs) | [ONNX](src/embeddings/onnx.rs), [worker protocol](src/embeddings/process.rs) and [cache](src/embeddings/cache.rs) |

### Follow a request

For `POST /projects/{id}/tools/call`, the project router selects the requested
project and initializes its router on first use. The API validates the tool
arguments. File tools read the workspace directly. Symbol, graph and semantic
tools read a snapshot maintained by the watcher. During startup, the watcher
publishes the parsed snapshot first so symbol queries can run while the
embedding worker prepares vectors.

### Find the matching tests

The [migration coverage map](docs/test-coverage.md) links the former Go and C suites to their current checks.

[API tests](tests/api/) share request helpers in [main.rs](tests/api/main.rs).
The [graph quality test](src/index/graph/quality_tests.rs) reads the
[original scenarios](tests/fixtures/graph_quality/cases.txt). The [integration scripts](tests/integration/) exercise the running binary
against reference builds, real models and remote databases. Run focused
checks from the workspace root.

```sh
cargo test --locked --release --all-features --test api projects::
cargo test --locked --release --all-features --test api graph::
cargo test --locked --release --all-features --test vector
```

## Try it from the checkout root

Install stable Rust, a C/C++ compiler for Tree-sitter and USearch, and on Linux
pkg-config and the OpenSSL development headers. Git tools require Git.
The standalone server does not require Node.js, Go, CMake or the legacy submodules.

```sh
export CODEBERG_HOME="$(mktemp -d)"
export CODEBERG_HTTP_PORT=18080
export CODEBERG_ROOTS="$(printf 'demo\t%s' "$PWD/backend")"
CODEBERG_VECTOR=false cargo run --locked --bin codeberg-d
```

From another terminal, wait for `ready` before using graph tools.

```sh
curl -s http://127.0.0.1:18080/health
curl -s http://127.0.0.1:18080/tools/call -H 'Content-Type: application/json' \
  -d '{"name":"file_outline","args":{"repo":"demo","path":"src/main.rs"}}'
```

Use a separate home for experiments. Project registration writes to
`projects.json`. Supply multiple roots as newline-separated key and absolute
path pairs with a tab between them. Limit access to trusted local clients.

For the full browser app via the Go launcher, install Go 1.27+. Node 22+ and npm
are only needed at build time to compile the static `web-ui/dist` assets.
Rebuild with `make build` after editing Rust code.

```sh
make build
(cd launcher && CODEBERG_HOME="$(mktemp -d)" go run ./cmd/codeberg --no-vector)
```

## Semantic search

`make build-rust` enables the optional `onnx` feature. For native Jina inference,
set `ORT_DYLIB_PATH` to the ONNX Runtime 1.22 shared library,
`CBERG_MODEL` to the ONNX model alongside its `tokenizer.json`,
`CBERG_EMBED_BACKEND=onnx` and `CODEBERG_VECTOR=true`.
The other adapters use the external embedding worker configured by the launcher.
Idle models unload after 300 seconds by default. Set
`CBERG_EMBED_IDLE_SECONDS=0` to keep them loaded.

USearch defaults to i8. Use `CBERG_INDEX_QUANT=f32` for full precision.
The embedding cache uses a `.rust-v1` suffix. The daemon saves parsed metadata
under `projects/<id>/index/` in Codeberg home, independently of the vector
backend. On restart it checks file digests and restores chunk bodies from
source ranges. The nearest-neighbor index is rebuilt. Chunk IDs can change
when files change or the cache is rebuilt.
Remote providers use separate `codeberg_rust_` tables or collections. Avoid
concurrent writers. Project removal clears the Rust namespace for the current
roots, index path and provider. A changed URL or index path can leave data on
the previous service.

## Upgrading

Keep the existing home directory. The backend reads version 1 project catalogs,
retains project IDs and keys, and rebuilds the index from source. It does not
convert the old C index files, graph or remote collections. Keep those until
the new results have been verified. Use `codeberg clean-index --dry-run` to
review the local files before pruning. External clients should use HTTP.
The old C ABI and Unix socket are retired. The release archive contains a small
compatibility script at the old indexer path because older updaters check for it.

For a training export, run `target/release/codeberg-d --export-chunks NAME DIRECTORY`.
The command writes one JSON record per chunk to stdout and exits without starting
a server or loading a model.

## Reproduce the checks

Run from the checkout root with Python 3, Git and Rust installed.

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
make build-rust
```

CI checks out the last combined tree at
`f9d9a0c86d177d22348e051b2dc865f3e5649446` in a separate directory.
Only the comparison job needs the former Go and C build dependencies.
With the three binaries available, run the following from the current checkout.

```sh
python3 backend/tests/integration/compare.py "$OLD_DAEMON" target/release/codeberg-d "$OLD_INDEXER"
python3 backend/tests/integration/stall.py target/release/codeberg-d
python3 backend/tests/integration/projects.py target/release/codeberg-d
```

The live comparison ignores process-local IDs and rounds floats to five
decimal places. It uses a deterministic embedding worker. To exercise real
inference, set `ORT_DYLIB_PATH` and run
`python3 backend/tests/integration/inference.py target/release/codeberg-d "$CBERG_MODEL"`.
To test a real MLX worker, run the same script with the model directory and
`mlx` as the last two arguments. Set `CBERG_EMBED_PYTHON` to the model's Python
interpreter. The manual packaging workflow's inference option tests Jina with
the bundled library and checks CoreML registration on macOS.

For remote tests, set `CBERG_TEST_QDRANT_URL` and `CBERG_TEST_POSTGRES_URL`
to disposable Qdrant and pgvector services, then run
`python3 backend/tests/integration/providers.py target/release/codeberg-d`.

## Coverage and limits

- The reference job checks 23 tool schemas and representative live responses.
- The Rust graph test uses all 37 original scenarios with their recorded
  tolerances. Default imports, re-exports and function values may stay unresolved.
- Indexing runs in the background. Startup scans eligible files and reuses
  cached graph inputs for unchanged files. The vector cache avoids inference for unchanged bodies.
  USearch is rebuilt after changes. Remote refreshes republish the full set.
  Qdrant publication can be interrupted between batches.
- Rust validates read-only pipelines before invoking host utilities directly.
  Install ripgrep and standard Unix text tools. Supported flags are listed in
  [filters.rs](src/workspace/pipeline/filters.rs). Host utility versions can affect
  output spacing and available flags. File operands belong in the first stage.
  Commands that write files or launch helpers are blocked.
