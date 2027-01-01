// Compare isolated local and delegated stores. Only the Rust child names its own home.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { loadAgentFixture } from './runtime_agent_fixture.mjs';

const executable = process.argv[2];
if (!executable) throw new Error('Pass the tool_owner_compare executable');

async function compare(local, remote, home, localHome) {
  const path = join(home, 'tool-settings.json');
  const localPath = join(localHome, 'tool-settings.json');

  for (const change of [
    { browserUse: true, webSearch: true, proactive: true },
    { browserVision: true },
    { webSearch: false, browserUse: false },
    { proactive: false },
  ]) {
    const expected = await local.update(change);
    const saved = await remote.update(change);
    assert.deepEqual(saved, JSON.parse(JSON.stringify(expected)));
    assert.equal(await readFile(path, 'utf8'), await readFile(localPath, 'utf8'));
    assert.deepEqual(await remote.current(), saved);
    assert.deepEqual(await remote.restore(), saved);

    const values = await local.environment();
    assert.deepEqual(await remote.environment(), { ...values, CODEBERG_BROWSER_SETTINGS_PATH: path });
  }
}

async function exercise(agent, directory) {
  const child = spawn(executable, [], { env: {}, timeout: 30000 });
  const exit = once(child, 'exit');
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  let server;

  try {
    const { value: home } = await lines.next();
    assert.ok(home, 'missing scratch home');

    const remote = new agent.PrivateToolSettings(join(home, 'w.sock'), home);
    const local = new agent.ToolSettingsStore({ home: directory, env: {} });
    await assert.rejects(remote.update({ browserUse: 'invalid' }), { status: 400 });

    // The switch is durable even when the Node callback is unreachable.
    await remote.update({ browserUse: true });
    await assert.rejects(remote.update({ browserUse: false }), { status: 503 });
    assert.equal((await remote.current()).browserUse, false);

    server = await agent.listenBrowserCancellation(join(home, 'c.sock'), home);
    await compare(local, remote, home, directory);
  } finally {
    server?.close();
    child.stdin.end();
    assert.deepEqual(await exit, [0, null]);
  }
}

const directory = await mkdtemp(join(tmpdir(), 'tool-compare-'));
try {
  const agent = await loadAgentFixture(directory, [
    'web/tools/browser-cancellation',
    'web/tools/private-settings',
    'web/tools/settings',
  ]);

  await exercise(agent, directory);
  console.log('Four private Tools operations matched the direct store and missing cleanup was reported');
} finally {
  await rm(directory, { recursive: true, force: true });
}
