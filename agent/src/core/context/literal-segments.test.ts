import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, expect, it } from 'vitest';

import { grepContext } from './grep.js';
import { ContextStore } from './store.js';
import { textSegments } from './text-stream.js';

let store: ContextStore;

beforeEach(async () => {
  store = ContextStore.open(await mkdtemp(join(tmpdir(), 'context-literal-')));
});

afterEach(async () => {
  await rm(store.root, { recursive: true, force: true });
});

it('skips complete lines without losing the partial Unicode match at the next chunk', async () => {
  const prefix = 'row\r\n'.repeat(6_553);
  const path = await store.writeRel('sample', prefix + 'A😀B\r\nlast');
  const rows = [];
  for await (const row of textSegments(path, undefined, 'A😀B')) rows.push(row);

  expect(rows.map(({ line, text }) => [line, text])).toEqual([[6_554, 'A😀B'], [6_555, 'last']]);
  expect(await grepContext(store, { path, pattern: 'A😀B' })).toBe(`${path}:6554:A😀B`);
});

it('resumes matching when a long matching line ends in a chunk without other hits', async () => {
  const first = 'needle' + 'x'.repeat(32_762);
  const path = await store.writeRel('long', first + '\n' + 'ignored\n'.repeat(8_192) + 'needle');
  const result = await grepContext(store, { path, pattern: 'needle' });

  expect(result.split('\n')).toEqual([expect.stringContaining(`${path}:1:needle`), `${path}:8194:needle`]);
});
