// Loaded only in the synthetic launcher environment. Never record request
// payloads, headers, full URLs, command lines or environment values.
import { subscribe } from 'node:diagnostics_channel';
import { appendFileSync } from 'node:fs';
import { basename, join } from 'node:path';

const { HOME, CODEBERG_DAEMON_URL, CODEBERG_SEARCH_CONTROL_URL, CODEBERG_UPDATE_CONTROL_URL } = process.env;

const peers = new Map();
for (const [name, url] of [
  ['daemon', CODEBERG_DAEMON_URL],
  ['search', CODEBERG_SEARCH_CONTROL_URL],
  ['update', CODEBERG_UPDATE_CONTROL_URL],
]) {
  if (url) peers.set(new URL(url).origin, name);
}

function record(event) {
  appendFileSync(join(HOME, 'node.trace'), event + '\n');
}

subscribe('undici:request:create', ({ request }) => {
  const peer = peers.get(request.origin);
  if (!peer) return;

  const path = request.path.split('?')[0].replace(/\/projects\/p-[a-f0-9]{16}/, '/projects/:id');
  record(`node → ${peer} ${request.method} ${path}`);
});

subscribe('child_process.spawn', ({ process: child }) => {
  if (basename(child.spawnfile) !== 'codeberg-d') return;

  for (const flag of ['--agent-worker', '--capabilities']) {
    if (child.spawnargs.includes(flag)) record(`node → codeberg-d ${flag}`);
  }
});
