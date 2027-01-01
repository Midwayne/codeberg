import { mkdir, mkdtemp, readFile, rm } from 'node:fs/promises';
import type { FileHandle } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, expect, it, vi } from 'vitest';
import { recoverInterruptedRun } from './recovery.js';
import type { SearchRun } from './types.js';

// Every handle the journal opens, so a test can see which ones were never closed.
const handles = vi.hoisted(() => new Map<FileHandle, boolean>());

vi.mock('node:fs/promises', async (original) => {
  const fs = await original<typeof import('node:fs/promises')>();

  return {
    ...fs,
    open: async (...args: Parameters<typeof fs.open>) => {
      const handle = await fs.open(...args);
      const close = handle.close.bind(handle);
      handles.set(handle, false);
      handle.close = async () => {
        handles.set(handle, true);

        return close();
      };

      return handle;
    },
  };
});

const { RunJournal } = await import('./journal.js');

let directory: string | undefined;

afterEach(async () => {
  handles.clear();
  if (directory) await rm(directory, { recursive: true, force: true });
  directory = undefined;
});

const chunk = (delta: string) => ({ kind: 'chunk' as const, chunk: { type: 'text-delta' as const, id: 'text', delta } });

it('writes an entry appended after close and releases its file instead of leaving it to garbage collection', async () => {
  directory = await mkdtemp(join(tmpdir(), 'codeberg-journal-handles-'));
  const journal = new RunJournal(directory);

  await journal.append(chunk('during the run'));
  await journal.close();

  // Late observations, such as a background job finishing after its run, still reach the journal.
  await journal.append(chunk('after the run'));
  await Promise.all([journal.append(chunk('late one')), journal.append(chunk('late two'))]);

  const lines = (await readFile(join(directory, 'events.jsonl'), 'utf8')).trim().split('\n');
  expect(lines.map((line) => JSON.parse(line).chunk.delta)).toEqual(['during the run', 'after the run', 'late one', 'late two']);
  expect([...handles.values()].every(Boolean)).toBe(true);
});

it('releases the recovery journal when checkpoint replacement fails', async () => {
  directory = await mkdtemp(join(tmpdir(), 'codeberg-recovery-handles-'));
  const journal = new RunJournal(directory);

  // A directory at the rename destination forces a real checkpoint failure.
  await mkdir(join(directory, 'run.json'));

  const run: SearchRun = {
    journal,
    record: {
      id: 'run',
      chatId: 'chat',
      requestId: 'request',
      fingerprint: 'fingerprint',
      status: 'running',
      createdAt: 1,
    },
    events: [],
    tools: [],
    controller: new AbortController(),
    listeners: new Set(),
    done: Promise.resolve(),
  };

  try {
    await expect(recoverInterruptedRun(run)).rejects.toMatchObject({ syscall: 'rename' });

    const events = await readFile(join(directory, 'events.jsonl'), 'utf8');
    expect(JSON.parse(events).chunk.type).toBe('error');
    expect([...handles.values()].every(Boolean)).toBe(true);
  } finally {
    await journal.close();
  }
});
