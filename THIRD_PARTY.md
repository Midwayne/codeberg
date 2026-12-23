# Third-party notices

The Rust backend resolves Tree-sitter, its language grammars, USearch and
other libraries through Cargo. See [Cargo.lock](Cargo.lock) for the pinned
versions and run `cargo metadata --locked --format-version 1` for their
declared licenses and source locations.

The database MCP server remains a Git submodule under
`third_party/multi-db-mcp-server`. Release archives include notices for
bundled runtimes and tools. See the [packaging guide](docs/releases.md).
