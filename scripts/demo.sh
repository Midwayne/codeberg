#!/usr/bin/env bash
# One-command UI demo: the real daemon and codeberg-web, with the scripted demo
# agent in place of an LLM, plus the Vite dev server for hot reload.
#
#   make demo                 start (reuses build/demo-home between runs)
#   make demo ARGS=--reset    start from an empty demo home
#
# Environment overrides:
#   CODEBERG_DEMO_HOME      demo data directory      (default <repo>/build/demo-home)
#   CODEBERG_DEMO_PROJECT   project directory to add (default the repository)
#   CODEBERG_DEMO_PORT      Vite UI port             (default 48190; daemon and API use +1, +2)
#   CODEBERG_DEMO_DELAY_MS  pause between streamed chunks (default 20)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEMO_HOME="${CODEBERG_DEMO_HOME:-$ROOT/build/demo-home}"
PROJECT="${CODEBERG_DEMO_PROJECT:-$ROOT}"
UI_PORT="${CODEBERG_DEMO_PORT:-48190}"
DAEMON_PORT=$((UI_PORT + 1))
API_PORT=$((UI_PORT + 2))
DAEMON_URL="http://127.0.0.1:$DAEMON_PORT"

log() { printf '› %s\n' "$*" >&2; }

reset_home() {
  if [[ "${1:-}" == "--reset" ]]; then
    log "resetting $DEMO_HOME"
    rm -rf "$DEMO_HOME"
  fi

  mkdir -p "$DEMO_HOME/logs"
}

build() {
  # Incremental, so a pulled daemon or core change is never left out.
  make -C "$ROOT" build-daemon >/dev/null
  test -d "$ROOT/agent/node_modules" || npm ci --prefix "$ROOT/agent"
  test -d "$ROOT/agent/web-ui/node_modules" || npm ci --prefix "$ROOT/agent/web-ui"

  # Always rebuild the agent so the server includes the demo provider and your changes.
  log "building the agent"
  npm run build --prefix "$ROOT/agent" >/dev/null
}

# Children first, so no grandchild is left running when its parent goes.
kill_tree() {
  local child
  for child in $(pgrep -P "$1" 2>/dev/null); do kill_tree "$child"; done

  kill "$1" 2>/dev/null || true
}

# Stop every process this script started, whichever way it exits.
cleanup() {
  trap - EXIT INT TERM

  local job
  for job in $(jobs -p); do kill_tree "$job"; done

  wait 2>/dev/null || true
}

wait_for() {
  local url="$1" name="$2"

  for _ in $(seq 1 120); do
    if curl -fsS -o /dev/null "$url" 2>/dev/null; then return 0; fi
    sleep 0.5
  done

  log "$name did not start; see $DEMO_HOME/logs"
  exit 1
}

start_daemon() {
  log "daemon on $DAEMON_URL (chunk-only search)"

  CODEBERG_HOME="$DEMO_HOME" CODEBERG_LOG_DIR="$DEMO_HOME/logs" \
    CODEBERG_HTTP_PORT="$DAEMON_PORT" CODEBERG_VECTOR=false CODEBERG_ROOTS= \
    CBERG_SOCKET="${TMPDIR:-/tmp}/codeberg-demo-$DAEMON_PORT.sock" \
    "$ROOT/core/build/bin/codeberg-d" >>"$DEMO_HOME/logs/daemon.out" 2>&1 &

  wait_for "$DAEMON_URL/projects" "codeberg-d"
}

# Add the project the way the browser does; 409 means a previous run added it.
add_project() {
  local body status
  body=$(node -e 'process.stdout.write(JSON.stringify({ root: process.argv[1], name: "Demo project" }))' "$PROJECT")
  status=$(curl -sS -o /dev/null -w '%{http_code}' -X POST "$DAEMON_URL/projects" \
    -H 'Content-Type: application/json' -d "$body")

  case "$status" in
    2*|409) log "project: $PROJECT" ;;
    *) log "could not add $PROJECT (HTTP $status); add a project in the browser instead" ;;
  esac
}

# Provider keys are cleared so the demo can never call, or bill, a real model.
start_api() {
  log "codeberg-web on http://127.0.0.1:$API_PORT with the demo agent"

  (cd "$ROOT/agent" && exec env -u ANTHROPIC_API_KEY -u OPENAI_API_KEY -u GOOGLE_GENERATIVE_AI_API_KEY \
    CODEBERG_HOME="$DEMO_HOME" CODEBERG_LOG_DIR="$DEMO_HOME/logs" \
    CODEBERG_DEMO_AGENT=1 CODEBERG_MODEL=demo:agent \
    CODEBERG_DAEMON_URL="$DAEMON_URL" CODEBERG_WEB_PORT="$API_PORT" \
    node dist/web.js >>"$DEMO_HOME/logs/web.out" 2>&1) &

  wait_for "http://127.0.0.1:$API_PORT/api/projects" "codeberg-web"
}

start_ui() {
  local ui="$ROOT/agent/web-ui"
  (cd "$ui" && node scripts/canvas-assets.mjs)

  log "open http://127.0.0.1:$UI_PORT  (Ctrl+C stops everything)"

  (cd "$ui" && CODEBERG_API_URL="http://127.0.0.1:$API_PORT" \
    exec node_modules/.bin/vite --host 127.0.0.1 --port "$UI_PORT" --strictPort) &
  wait
}

main() {
  reset_home "${1:-}"
  build

  trap cleanup EXIT
  trap 'cleanup; exit 0' INT TERM
  start_daemon
  add_project
  start_api
  start_ui
}

main "$@"
