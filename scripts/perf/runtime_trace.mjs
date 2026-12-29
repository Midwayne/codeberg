// Loaded only in the synthetic launcher environment. Never record request
// payloads, headers, full URLs, command lines or environment values.
import { ChildProcess } from 'node:child_process';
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

// Node 24 does not publish child_process.spawn on diagnostics_channel.
// Observe successful starts only inside this synthetic preload.
const spawn = ChildProcess.prototype.spawn;

ChildProcess.prototype.spawn = function (options) {
  const result = spawn.call(this, options);

  if (basename(this.spawnfile) === 'codeberg-d') {
    const flag = this.spawnargs[1];
    if (flag === '--agent-worker' || flag === '--capabilities') {
      this.once('spawn', () => record(`node → codeberg-d ${flag}`));
    }
  }

  return result;
};
