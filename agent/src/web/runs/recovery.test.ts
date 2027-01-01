import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';

import { WebSessionStore } from '../sessions/store.js';
import { RunJournal } from './journal.js';
import { SearchRuns } from './manager.js';
import type { ChatGenerator } from './types.js';

it('keeps a provider error and records one interruption across a repeated recovery', async () => {
  const home = await mkdtemp(join(tmpdir(), 'codeberg-recovery-'));
  const directory = join(home, '.runs', 'chat', 'run');
  const journal = new RunJournal(directory);
  const checkpoint = join(directory, 'run.json');
  const provider = { type: 'error', errorText: 'provider unavailable' } as const;

  const sessions = new WebSessionStore(home);
  const generate = vi.fn<ChatGenerator>();
  const runs = new SearchRuns(sessions, generate);

  try {
    await journal.create({
      id: 'run',
      chatId: 'chat',
      requestId: 'request',
      fingerprint: 'fingerprint',
      status: 'running',
      createdAt: 1,
    });

    await journal.append({ kind: 'chunk', chunk: provider });
    await journal.close();

    const pending = await readFile(checkpoint);
    const first = await runs.find('chat', 'run');

    expect(first?.events).toEqual([
      provider,
      { type: 'error', errorText: first?.record.error },
    ]);

    // Simulate a crash after the error sync but before checkpoint replacement.
    await writeFile(checkpoint, pending);
    const second = await runs.find('chat', 'run');

    expect(second?.events).toEqual(first?.events);
    expect((await journal.read())?.record.status).toBe('interrupted');
    expect(generate).not.toHaveBeenCalled();
  } finally {
    await journal.close();
    await runs.close();
    await rm(home, { recursive: true, force: true });
  }
});
