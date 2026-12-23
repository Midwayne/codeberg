# Codeberg builds the unified Rust backend by default.
ROOT       := $(abspath $(dir $(lastword $(MAKEFILE_LIST))))
DAEMON     := $(ROOT)/backend
AGENT      := $(ROOT)/agent
LAUNCHER   := $(ROOT)/launcher
BIN        := $(ROOT)/target/release
DAEMON_ENV ?= $(DAEMON)/.env
AGENT_ENV  ?= $(AGENT)/.env
# Packaging (see the `dist` target). DISTDIR is where the self-contained payload
# is assembled. DIST_PREFIX optionally bakes an absolute payload path into the
# launcher (for an in-place install at a known prefix); left empty the build is
# *relocatable* — the launcher finds its payload at ../libexec relative to its
# own binary, so an extracted tarball works wherever it lands.
DISTDIR     ?= $(ROOT)/dist
DIST_PREFIX ?=
VERSION     := $(shell cat $(ROOT)/VERSION)

# $(call load_env,FILE): source FILE (if present) into the recipe shell. One
# logical line so the exported vars survive through to the exec/run that follows.
load_env = if [ -f "$(1)" ]; then set -a; . "$(1)"; set +a; echo "› loaded $(1)"; else echo "› no $(1); using current environment"; fi

DBMCP      := $(ROOT)/third_party/multi-db-mcp-server
DBMCP_BIN  := $(ROOT)/build/dbmcp

.PHONY: build build-rust build-daemon test clean rebuild submodules help check set-version \
        daemon-test daemon-lint daemon-check launcher-lint launcher-check build-agent build-web-ui build-dbmcp update-dbmcp \
        agent-test agent-check dist format run-daemon run-agent-web demo test-index-providers

help:
	@echo "make build           Build target/release/codeberg-d with ONNX support"
	@echo "make run-daemon      Start the backend using backend/.env"
	@echo "make test [TEST=...] Run Rust tests, optionally matching a name"
	@echo "make check           Format check, Clippy and backend tests"
	@echo "make launcher-check  Lint, vet and test the CLI"
	@echo "make agent-check     Check the agent and web UI after installing npm dependencies"
	@echo "make demo            Run the full app with a scripted model"
	@echo "make dist            Build a relocatable installation"

submodules:
	git -C "$(ROOT)" submodule update --init third_party/multi-db-mcp-server

build build-daemon: build-rust

build-rust:
	cargo build --locked --release --all-features --target-dir "$(ROOT)/target"

test daemon-test:
	cargo test --locked --release --all-features $(TEST)

test-index-providers: build-rust
	python3 backend/tests/integration/providers.py "$(BIN)/codeberg-d"

clean:
	cargo clean --target-dir "$(ROOT)/target"

rebuild: clean
	$(MAKE) build

daemon-lint:
	cargo fmt --all --check
	cargo clippy --locked --release --all-targets --all-features -- -D warnings

check daemon-check: daemon-lint test

format:
	cargo fmt --all
	./scripts/format.sh

launcher-lint:
	cd $(LAUNCHER) && go run ./cmd/launcher-lint -root $(LAUNCHER)

launcher-check: launcher-lint
	cd $(LAUNCHER) && go vet ./... && go test ./...

build-agent:
	cd $(AGENT) && npm ci && npm run build

# dbmcp is the built-in database MCP server (third_party/multi-db-mcp-server).
# GOTOOLCHAIN=auto downloads the Go version pinned by that submodule's go.mod
# when the system toolchain is older. The binary is gitignored under build/.
build-dbmcp:
	@test -f $(DBMCP)/go.mod || $(MAKE) submodules
	mkdir -p $(dir $(DBMCP_BIN))
	cd $(DBMCP) && GOTOOLCHAIN=auto go build -o $(DBMCP_BIN) .

# Fast-forward the submodule to the branch recorded in .gitmodules (main) and
# rebuild. Commit the updated gitlink to pin the new revision. Tool schemas are
# read from the server at startup, so this is the only step upstream tool
# changes need.
update-dbmcp:
	git -C $(ROOT) submodule update --init --remote third_party/multi-db-mcp-server
	$(MAKE) build-dbmcp

# The browser chat SPA served by `codeberg` / codeberg-web. The server
# resolves it at agent/web-ui/dist (a sibling of agent/dist/web.js), so building
# it here lets the server use the rich UI instead of the fallback page.
build-web-ui:
	cd $(AGENT)/web-ui && npm ci && npm run build

agent-test:
	cd $(AGENT) && npm ci && npm test

agent-check:
	cd $(AGENT) && npm run lint && npm run test:lint && npm run typecheck && npm test && npm run build
	cd $(AGENT)/web-ui && npm run lint && npm run typecheck && npm run build

# --- Package -----------------------------------------------------------------

# `make dist` assembles a self-contained, relocatable tree the launcher runs
# from without a source checkout or build toolchain — the input to
# scripts/package-release.sh, which adds bundled runtimes and native libraries:
#
#   <DISTDIR>/bin/codeberg                                       the launcher
#   <DISTDIR>/libexec/core/build/bin/codeberg-d                  Rust backend
#   <DISTDIR>/libexec/agent/dist/*.js + .../agent/node_modules   node resolves up from dist/
#   <DISTDIR>/libexec/agent/web-ui/dist                          browser SPA (sibling of dist/web.js)
#   <DISTDIR>/libexec/build/dbmcp                                built-in database MCP server
#   <DISTDIR>/libexec/scripts/fetch-model.sh                     runtime model download
#
# The launcher locates its payload at ../libexec relative to its own (symlink-
# resolved) binary, so the whole tree can be extracted anywhere — `bin/` and
# `libexec/` just have to stay siblings.
#
#   make dist DISTDIR=/assemble/here [DIST_PREFIX=/baked/runtime/path]
#
dist: build-daemon build-agent build-web-ui build-dbmcp
	@echo "› assembling dist into $(DISTDIR)"
	rm -rf "$(DISTDIR)"
	mkdir -p "$(DISTDIR)/bin" "$(DISTDIR)/libexec/core/build/bin" "$(DISTDIR)/libexec/agent/web-ui" "$(DISTDIR)/libexec/scripts" "$(DISTDIR)/libexec/build"
	cp "$(BIN)/codeberg-d" "$(DISTDIR)/libexec/core/build/bin/"
	cp -R "$(AGENT)/dist" "$(DISTDIR)/libexec/agent/dist"
	cp -R "$(AGENT)/web-ui/dist" "$(DISTDIR)/libexec/agent/web-ui/dist"
	cp "$(AGENT)/package.json" "$(AGENT)/package-lock.json" "$(DISTDIR)/libexec/agent/"
	cd "$(DISTDIR)/libexec/agent" && npm ci --omit=dev --no-audit --no-fund
	cp "$(ROOT)/scripts/fetch-model.sh" "$(DISTDIR)/libexec/scripts/"
	cp "$(ROOT)/scripts/embedding_setup.py" "$(ROOT)/scripts/embedding_worker.py" "$(DISTDIR)/libexec/scripts/"
	cp "$(ROOT)/scripts/embedding_gemma_mlx.py" "$(DISTDIR)/libexec/scripts/"
	cp "$(DBMCP_BIN)" "$(DISTDIR)/libexec/build/dbmcp"
	cd "$(LAUNCHER)" && go build \
	  -ldflags "-X codeberg.org/codeberg/launcher/internal/config.BuildDist=$(DIST_PREFIX) -X main.version=$(VERSION)" \
	  -o "$(DISTDIR)/bin/codeberg" ./cmd/codeberg
	@echo "✓ dist ready — run: $(DISTDIR)/bin/codeberg"

# --- Run ---------------------------------------------------------------------

run-daemon: build-daemon
	@$(call load_env,$(DAEMON_ENV)); \
	echo "› codeberg-d  http=:$${CODEBERG_HTTP_PORT:-8080}"; \
	exec "$(BIN)/codeberg-d"

# Serve the browser chat UI. Builds the SPA too so the rich UI shows (without it
# the server still works, falling back to an embedded page). Port: CODEBERG_WEB_PORT.
run-agent-web:
	@test -f $(AGENT)/dist/web.js || $(MAKE) build-agent
	@test -f $(AGENT)/web-ui/dist/index.html || $(MAKE) build-web-ui
	@$(call load_env,$(AGENT_ENV)); \
	if [ -z "$${CODEBERG_MODEL:-}" ]; then echo "error: set CODEBERG_MODEL=provider:model in $(AGENT_ENV) (e.g. anthropic:claude-haiku-4-5) plus the matching API key"; exit 1; fi; \
	cd $(AGENT) && exec node dist/web.js

# Daemon + codeberg-web + Vite hot reload, with the scripted `demo` model instead
# of an LLM, in a separate home (build/demo-home) and ports (48190–48192).
demo:
	./scripts/demo.sh $(ARGS)

set-version:
	./scripts/set-version.sh $(v)

.DEFAULT_GOAL := build
