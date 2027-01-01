#!/usr/bin/env bash
# One-command UI demo: pure-Rust codeberg-d --web-standalone-v1 with the
# scripted demo model in place of an LLM, plus optional Vite hot reload.
#
#   make demo                 start (reuses build/demo-home between runs)
#   make demo ARGS=--reset    start from an empty demo home
#   make demo ARGS=--dev-ui   also run Vite dev server from web-ui/ for hot reload
#
# Environment overrides:
#   CODEBERG_DEMO_HOME      demo data directory      (default <repo>/build/demo-home)
#   CODEBERG_DEMO_PROJECT   project directory to add (default the repository)
#   CODEBERG_DEMO_PORT      public UI port           (default 48190; daemon uses +1, standalone web +2 when --dev-ui)
#   CODEBERG_DEMO_DELAY_MS  pause between streamed chunks (default 20)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEMO_HOME="${CODEBERG_DEMO_HOME:-$ROOT/build/demo-home}"
PROJECT="${CODEBERG_DEMO_PROJECT:-$ROOT}"
UI_PORT="${CODEBERG_DEMO_PORT:-48190}"
DAEMON_PORT=$((UI_PORT + 1))
API_PORT=$UI_PORT
DAEMON_URL="http://127.0.0.1:$DAEMON_PORT"
RESET=0
DEV_UI=0

for arg in "$@"; do
  case "$arg" in
    --reset) RESET=1 ;;
    --dev-ui) DEV_UI=1 ;;
    *) echo "unknown flag: $arg" >&2; exit 2 ;;
  esac
done

if ((DEV_UI)); then
  API_PORT=$((UI_PORT + 2))
fi

log() { printf '› %s\n' "$*" >&2; }

reset_home() {
  if ((RESET)); then
    log "resetting $DEMO_HOME"
    rm -rf "$DEMO_HOME"
  fi

  mkdir -p "$DEMO_HOME/logs"
}

build() {
  make -C "$ROOT" build-daemon >/dev/null

  if ((DEV_UI)); then
    test -d "$ROOT/web-ui/node_modules" || npm ci --prefix "$ROOT/web-ui"
  elif [[ ! -f "$ROOT/web-ui/dist/index.html" ]]; then
    make -C "$ROOT" build-web-ui >/dev/null
  fi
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

# Provider keys are cleared so the demo can never call, or bill, a real model.
start_daemon() {
  log "codeberg-d standalone on http://127.0.0.1:$API_PORT (daemon :$DAEMON_PORT, demo model)"

  env -u ANTHROPIC_API_KEY -u OPENAI_API_KEY -u GOOGLE_GENERATIVE_AI_API_KEY \
    CODEBERG_HOME="$DEMO_HOME" CODEBERG_LOG_DIR="$DEMO_HOME/logs" \
    CODEBERG_HTTP_PORT="$DAEMON_PORT" CODEBERG_VECTOR=false CODEBERG_ROOTS= \
    CODEBERG_DEMO_AGENT=1 CODEBERG_MODEL=demo:agent \
    CODEBERG_WEB_ROOT="$ROOT/web-ui/dist" \
    "$ROOT/target/release/codeberg-d" --web-standalone-v1 "$API_PORT" \
    >>"$DEMO_HOME/logs/daemon.out" 2>&1 &

  wait_for "$DAEMON_URL/projects" "codeberg-d"
  wait_for "http://127.0.0.1:$API_PORT/api/projects" "codeberg-d web UI"
}

# Add the project the way the browser does; 409 means a previous run added it.
add_project() {
  local body status
  body=$(python3 -c 'import json, sys; print(json.dumps({"root": sys.argv[1], "name": "Demo project"}))' "$PROJECT")
  status=$(curl -sS -o /dev/null -w '%{http_code}' -X POST "$DAEMON_URL/projects" \
    -H 'Content-Type: application/json' -d "$body")

  case "$status" in
    2*|409) log "project: $PROJECT" ;;
    *) log "could not add $PROJECT (HTTP $status); add a project in the browser instead" ;;
  esac
}

start_ui() {
  if ((!DEV_UI)); then
    log "open http://127.0.0.1:$API_PORT  (Ctrl+C stops everything)"
    wait
    return
  fi

  local ui="$ROOT/web-ui"
  (cd "$ui" && node scripts/canvas-assets.mjs)

  log "open http://127.0.0.1:$UI_PORT  (Vite hot reload; Ctrl+C stops everything)"

  (cd "$ui" && CODEBERG_API_URL="http://127.0.0.1:$API_PORT" \
    exec node_modules/.bin/vite --host 127.0.0.1 --port "$UI_PORT" --strictPort) &
  wait
}

main() {
  reset_home
  build

  trap cleanup EXIT
  trap 'cleanup; exit 0' INT TERM
  start_daemon
  add_project
  start_ui
}

main "$@"
