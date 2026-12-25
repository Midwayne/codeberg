import { join } from 'node:path';
import { readFile } from 'node:fs/promises';
import { expect, it, vi } from 'vitest';
import { DaemonClient } from '../client.js';
import { ContextStore } from '../context/store.js';
import { wrapToolOutputs } from '../context/wrap.js';
import { daemonToolSource } from './daemon.js';
import { searchCodeSource } from './search-code.js';

const url = process.env.AGENT_REPLAY_URL;
const replay = it.skipIf(!url);
const options = { toolCallId: 'test', messages: [], context: undefined };

replay('publishes local daemon spill content and returns matching previews', async () => {
  const daemon = new DaemonClient(url!);
  const store = ContextStore.open(join(process.env.CODEBERG_HOME!, 'context'));
  const tools = wrapToolOutputs(await daemonToolSource({ daemon }).tools(), store);
  const args = { repo: 'repo', path: 'large.txt' };
  const native = vi.spyOn(daemon, 'budgeted');
  const preview = await tools.read_file.execute!(args as never, options);
  const response = await native.mock.results[0].value;
  expect(response.spill.bytes).toBeGreaterThan(50000);
  expect(response.result).toBeUndefined();
  const raw = await daemon.callTool('read_file', args);
  console.log('response bytes', Buffer.byteLength(JSON.stringify({ result: raw })), Buffer.byteLength(JSON.stringify(response)));
  const path = String(preview).match(/^\[spilled to (.*?) —/)?.[1];
  expect(path).toBeTruthy();
  expect(JSON.parse(await readFile(path!, 'utf8'))).toEqual(raw);
});

replay('compares native search and batch results to original calls', async () => {
  const old = new DaemonClient(url!);
  const current = new DaemonClient(url!);
  await current.listTools();
  const legacy = { search: old.search.bind(old), callTool: old.callTool.bind(old) } as DaemonClient;
  const search = async (daemon: DaemonClient) => {
    const tools = await searchCodeSource({ daemon, defaultK: 8, onResults: () => {} }).tools();

    return () => tools.search_code.execute!({ query: 'needle' } as never, options);
  };
  const batch = (daemon: DaemonClient) => () => Promise.all(Array.from({ length: 8 }, (_, i) =>
    daemon.callTool('file_outline', { repo: 'repo', path: 'file' + i + '.rs' })));

  const before = await search(legacy);
  const after = await search(current);
  const hits = await after();
  expect(hits).toMatchObject(await before() as object);
  expect(JSON.stringify(hits)).toContain('fn needle');
  expect(await batch(current)()).toEqual(await batch(old)());

  for (const [name, run] of Object.entries({ before, after, single: batch(old), grouped: batch(current) })) {
    const times = [];
    for (let trial = 0; trial < 6; trial++) {
      const start = performance.now();
      for (let i = 0; i < 100; i++) await run();
      if (trial) times.push(Math.round(performance.now() - start));
    }
    console.log(name, times);
  }
}, 120000);
