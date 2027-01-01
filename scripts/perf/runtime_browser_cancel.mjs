// Run one disposable Rust settings owner with Node's actual browser registry.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { loadAgentFixture } from './runtime_agent_fixture.mjs';

const executable = process.argv[2];
if (!executable) throw new Error('Pass the browser_cancel_compare executable');

async function exercise(browser) {
  const child = spawn(executable, [], { env: {}, timeout: 20000 });
  const exit = once(child, 'exit');
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  let server;

  try {
    const { value: home } = await lines.next();
    assert.ok(home, 'owner failed to create a scratch home');
    server = await browser.listenBrowserCancellation(join(home, 'c.sock'), home);

    const config = browser.browserConfig({
      CODEBERG_HOME: home,
      CODEBERG_BROWSER_USE: 'true',
      CODEBERG_BROWSER_SETTINGS_PATH: join(home, 'tool-settings.json'),
      CODEBERG_BROWSER_UV: await browser.writeFakeBrowserWorker(home),
    }, 'openai:test-model');

    await browser.runBrowserTask(config, 'Read', undefined, { keep_open: true });
    assert.equal(browser.listBrowserSessions(config).length, 1);

    child.stdin.write('disable\n');
    assert.equal((await lines.next()).value, 'confirmed');
    assert.equal(browser.listBrowserSessions(config).length, 0);
    assert.equal(JSON.parse(await readFile(join(home, 'lifecycle'), 'utf8')).state, 'closed');
    await assert.rejects(browser.runBrowserTask(config, 'Read'), /disabled/);

    child.stdin.end('done\n');
    assert.deepEqual(await exit, [0, null]);
  } finally {
    server?.close();
    await browser.closeBrowserSessions();
    child.stdin.end();
    await exit;
  }
}

const directory = await mkdtemp(join(tmpdir(), 'browser-compare-'));
try {
  const browser = await loadAgentFixture(directory, [
    'web/tools/browser-cancellation',
    'core/browser/config',
    'core/browser/runner',
    'core/browser/sessions',
    'core/browser/test-fixtures',
  ]);

  await exercise(browser);
  console.log('Rust disable closed the retained browser and blocked stale settings');
} finally {
  await rm(directory, { recursive: true, force: true });
}
