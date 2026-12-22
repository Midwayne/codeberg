# Unified Rust backend

One Cargo workspace builds one loopback HTTP server, `codeberg-d`. It parses files,
maintains the graph, watches for edits and answers tool requests in process.
The source launcher can select this backend. Release packaging still uses the
Go daemon and C indexer while we check compatibility.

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

For the browser UI, use the launcher from this branch with Go, Node 22+
and npm installed. The Rust option skips the automatic legacy build dependency
installer. Run `make build-rust` again after editing Rust code.

```sh
make build-rust
(cd launcher && CODEBERG_HOME="$(mktemp -d)" CODEBERG_BACKEND=rust go run ./cmd/codeberg --no-vector)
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
Remote providers use separate `codeberg_rust_` tables or collections and
republish vectors on changes. Use disposable services for testing. Avoid
concurrent writers and remove test tables or collections after use.
Project removal does not drop remote storage.

## Reproduce the checks

Run from the checkout root with Python 3, Git and Rust installed.

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
make build-rust
```

To compare against the reference implementations, build the legacy C indexer
with `make build-core` first. This requires the legacy build dependencies and
submodules. The Go comparison also uses ripgrep.

```sh
(cd daemon && go build -o ../target/legacy-codeberg-d ./cmd/codeberg-d)
(cd daemon && CODEBERG_RUST_BIN="$PWD/../target/release/codeberg-d" go test -count=1 ./...)
python3 backend/tests/compare.py target/legacy-codeberg-d target/release/codeberg-d
```

The live comparison ignores process-local IDs and rounds floats to five
decimal places. It uses a deterministic embedding worker. To exercise real
inference, set `ORT_DYLIB_PATH` and run
`python3 backend/tests/onnx.py target/release/codeberg-d "$CBERG_MODEL"`.
For remote tests, set `CBERG_TEST_QDRANT_URL` and `CBERG_TEST_POSTGRES_URL`
to disposable Qdrant and pgvector services, then run
`python3 backend/tests/providers.py target/release/codeberg-d`.

## Checklist before switching releases

- [x] Compare all 23 tool schemas and the vector-disabled registry with Go.
- [x] Compare representative file, Git, pipeline, symbol, graph and search responses.
- [x] Exercise imported calls in nine language families, edits, background indexing,
      project routing, cache reuse and local and remote vector retrieval.
- [x] Trace class inheritance, Go receiver methods, Rust impl methods and callback values.
- [ ] Expand graph parity for lexical scopes, imported types and
      ambiguous symbols. Compare the full language and document fixture sets.
- [ ] Match remaining pipeline flags, sed operations, ignored paths, Git edge
      cases, errors and limits. The Rust pipeline executes a read-only subset.
- [ ] Test worker failures, stalled requests, cancellations, retries, missed
      filesystem events, desktop pickers and all real embedding adapters.
- [ ] Validate cache migration, project deletion, remote cleanup, recovery
      after interrupted publication and large-repository memory and latency.
- [ ] Run end-to-end UI, upgrade and packaging checks on Linux and both macOS
      architectures before removing the legacy build and reference binaries.
