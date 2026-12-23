# Unified Rust backend

One Cargo workspace builds one loopback HTTP server, `codeberg-d`. It parses files,
maintains the graph, watches for edits and answers tool requests in process.
The launcher uses this binary for both source checkouts and prebuilt installations.
The [HTTP API](docs/http.md) remains the integration point for the agent.

## Try it from the checkout root

Install stable Rust, a C/C++ compiler for Tree-sitter and USearch, and on Linux
pkg-config and the OpenSSL development headers. Git tools require Git.
The standalone server does not require Go, CMake or the legacy submodules.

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

For the browser UI, install Go 1.27+, Node 22+ and npm. The Go launcher
and optional database MCP server are separate programs. Rebuild with
`make build` after editing Rust code.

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
The embedding cache uses a `.rust-v1` suffix. The Rust backend rebuilds
the graph and nearest-neighbor index at startup. Chunk IDs can change.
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
python3 backend/tests/compare.py "$OLD_DAEMON" target/release/codeberg-d "$OLD_INDEXER"
python3 backend/tests/stall.py target/release/codeberg-d
```

The live comparison ignores process-local IDs and rounds floats to five
decimal places. It uses a deterministic embedding worker. To exercise real
inference, set `ORT_DYLIB_PATH` and run
`python3 backend/tests/onnx.py target/release/codeberg-d "$CBERG_MODEL"`.
To test a real MLX worker, run the same script with the model directory and
`mlx` as the last two arguments. Set `CBERG_EMBED_PYTHON` to the model's Python
interpreter. The manual packaging workflow's inference option tests Jina with
the bundled library and checks CoreML registration on macOS.

For remote tests, set `CBERG_TEST_QDRANT_URL` and `CBERG_TEST_POSTGRES_URL`
to disposable Qdrant and pgvector services, then run
`python3 backend/tests/providers.py target/release/codeberg-d`.

## Coverage and limits

- The reference job checks 23 tool schemas and representative live responses.
- The Rust graph test uses all 37 original scenarios with their recorded
  tolerances. Default imports, re-exports and function values may stay unresolved.
- Indexing runs in the background. Startup scans eligible files and rebuilds
  the graph in memory. The vector cache avoids inference for unchanged bodies.
  USearch is rebuilt after changes. Remote refreshes republish the full set.
  Qdrant publication can be interrupted between batches.
- Rust validates read-only pipelines before invoking host utilities directly.
  Install ripgrep and standard Unix text tools. Supported flags are listed in
  [filters.rs](src/files/pipeline/filters.rs). Host utility versions can affect
  output spacing and available flags. File operands belong in the first stage.
  Commands that write files or launch helpers are blocked.
