use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use tempfile::TempDir;

const FALLBACK_WORKER_SOURCE: &str = r#"import { createInterface } from 'node:readline';

const delayMs = Math.max(0, Number(process.env.CODEBERG_DEMO_DELAY_MS ?? '0') || 0);
const active = new Map();
let shuttingDown = false;
let drainResolve = null;

function send(frame) {
  process.stdout.write(`${JSON.stringify({ version: 1, ...frame })}\n`);
}

function promptText(msg) {
  if (typeof msg.prompt === 'string') return msg.prompt;
  const list = Array.isArray(msg.messages) ? msg.messages : [];
  for (let i = list.length - 1; i >= 0; i -= 1) {
    const parts = Array.isArray(list[i]?.parts) ? list[i].parts : [];
    const text = parts.filter((p) => p?.type === 'text').map((p) => p.text ?? '').join(' ');
    if (text) return text;
  }
  return '';
}

function waitMs(ms, signal) {
  if (ms <= 0 || signal.aborted) return Promise.resolve();
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      signal.removeEventListener('abort', onAbort);
      resolve();
    }, ms);
    const onAbort = () => {
      clearTimeout(timer);
      resolve();
    };
    signal.addEventListener('abort', onAbort, { once: true });
  });
}

function maybeFinishDrain() {
  if (shuttingDown && active.size === 0 && drainResolve) {
    const resolve = drainResolve;
    drainResolve = null;
    resolve();
  }
}

async function runTurn(msg) {
  const id = msg.id;
  const controller = new AbortController();
  active.set(id, controller);
  const { signal } = controller;
  const text = promptText(msg);
  const isSlow = text.includes('think');
  const steps = isSlow ? 10 : 3;
  const stepDelay = isSlow ? Math.max(delayMs, 25) : delayMs;

  try {
    send({ type: 'event', id, data: { type: 'start', messageId: `a-${id}` } });

    for (let i = 0; i < steps; i += 1) {
      await waitMs(stepDelay, signal);
      if (signal.aborted) {
        send({ type: 'end', id, status: 'cancelled' });
        return;
      }

      if (i === 0 && text.includes('chunk')) {
        send({
          type: 'tool',
          id,
          data: { tool: 'grep', input: { pattern: 'chunk' }, output: 'fallback match' },
        });
      }

      if (i === 1) {
        send({ type: 'event', id, data: { type: 'text-start', id: `t-${id}` } });
        send({
          type: 'event',
          id,
          data: { type: 'text-delta', id: `t-${id}`, delta: `fallback reply for ${text || 'turn'}` },
        });
        send({ type: 'event', id, data: { type: 'text-end', id: `t-${id}` } });
      }
    }

    send({ type: 'event', id, data: { type: 'finish' } });
    send({ type: 'usage', id, data: { inputTokens: 1, outputTokens: 1 } });
    send({ type: 'end', id, status: 'completed' });
  } finally {
    active.delete(id);
    maybeFinishDrain();
  }
}

const rl = createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);

  if (msg.op === 'start') {
    if (shuttingDown) {
      send({ type: 'rejected', id: msg.id, code: 'closed' });
      return;
    }
    void runTurn(msg);
  } else if (msg.op === 'cancel') {
    active.get(msg.id)?.abort();
  } else if (msg.op === 'shutdown') {
    shuttingDown = true;
    const drained = active.size === 0
      ? Promise.resolve()
      : new Promise((resolve) => {
          drainResolve = resolve;
        });
    void drained.then(() => {
      send({ type: 'shutdown' });
      process.exit(0);
    });
  }
});

send({ type: 'ready' });
"#;

static FALLBACK_DIR: OnceLock<TempDir> = OnceLock::new();

fn find_real_bundle() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("CODEBERG_EXECUTION_SCRIPT") {
        let candidate = PathBuf::from(path);
        if candidate.exists() {
            return Some(candidate);
        }
    }

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("backend dir has repo parent")
        .to_path_buf();

    let local = repo_root.join("agent/dist/execution.js");
    if local.exists() {
        return Some(local);
    }

    if let Ok(dot_git) = fs::read_to_string(repo_root.join(".git")) {
        if let Some(gitdir) = dot_git.trim().strip_prefix("gitdir:") {
            let main_git = PathBuf::from(gitdir.trim());
            if let Some(main_root) = main_git
                .parent()
                .and_then(Path::parent)
                .and_then(Path::parent)
            {
                let shared = main_root.join("agent/dist/execution.js");
                if shared.exists() {
                    return Some(shared);
                }
            }
        }
    }

    None
}

fn fallback_worker_path() -> PathBuf {
    let dir = FALLBACK_DIR.get_or_init(|| {
        let temp = tempfile::tempdir().expect("create fallback worker tempdir");
        fs::write(
            temp.path().join("fallback_worker.mjs"),
            FALLBACK_WORKER_SOURCE,
        )
        .expect("write fallback worker script");
        temp
    });

    dir.path().join("fallback_worker.mjs")
}

pub fn resolve_execution_bundle() -> PathBuf {
    let force_fallback =
        std::env::var_os("CODEBERG_EXECUTION_SCRIPT").is_some_and(|val| val == "__fallback__");

    if !force_fallback {
        if let Some(real) = find_real_bundle() {
            return real;
        }
    }

    fallback_worker_path()
}
