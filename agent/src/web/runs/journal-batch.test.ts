import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';
import { DaemonClient } from '../../core/client.js';
import type { ContextStore } from '../../core/context/store.js';
import { recordToolExecutions, toolJournal } from '../../core/runs/tools.js';
import { batchTool } from '../../core/tools/batch.js';
import { daemonToolSource } from '../../core/tools/daemon.js';
import { withToolTimeouts } from '../../core/tools/timeout.js';
import { RunJournal } from './journal.js';

it('persists every start before dispatching a single web lookup batch', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'journal-batch-'));
  const journal = new RunJournal(dir);
  const events = async () => (await readFile(join(dir, 'events.jsonl'), 'utf8'))
    .trim().split('\n').map((line) => JSON.parse(line).state);
  const starts: string[][] = [];
  vi.stubGlobal('fetch', async (url: URL) => {
    if (url.pathname === '/tools') return Response.json({
      batch: ['file_outline'], tools: [{ name: 'file_outline', description: '', schema: { type: 'object' } }],
    });
    starts.push(await events());

    return Response.json({ results: [{ result: 1 }, { result: 2 }] });
  });
  try {
    const daemon = new DaemonClient('http://localhost');
    const timed = withToolTimeouts(await daemonToolSource({ daemon }).tools(), 600_000);
    const { batch } = batchTool(recordToolExecutions(timed), {} as ContextStore);
    const calls = [1, 2].map((i) => ({ tool: 'file_outline', args: { path: String(i) } }));
    await toolJournal.run({ pending: new Set(), append: (entry) => journal.append(entry) },
      () => batch.execute!({ calls } as never, { toolCallId: 'batch', messages: [], context: undefined }));

    expect(starts).toEqual([['started', 'started']]);
    expect(await events()).toEqual(['started', 'started', 'completed', 'completed']);
  } finally {
    vi.unstubAllGlobals();
    await journal.close();
    await rm(dir, { recursive: true, force: true });
  }
});
