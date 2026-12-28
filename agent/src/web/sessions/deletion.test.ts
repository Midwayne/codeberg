import { mkdir, mkdtemp, readFile, rm, unlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';

import { SPILL_CHARS } from './blobs.js';
import { WebSessionStore } from './store.js';

vi.mock('node:fs/promises', { spy: true });

it('preserves the journal and spilled content when removing the chat file fails', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'failed-chat-removal-'));
  const store = new WebSessionStore(dir, false);

  try {
    const saved = await store.upsert({
      id: 'chat',
      messages: [{ id: 'q', role: 'user', parts: [{ type: 'text', text: 'x'.repeat(SPILL_CHARS) }] }],
    });

    const run = join(dir, '.runs', 'chat', 'run');
    const events = join(run, 'events.jsonl');
    await mkdir(run, { recursive: true });
    await writeFile(events, '{}\n');

    const failure = Object.assign(new Error('permission denied'), { code: 'EACCES' });
    vi.mocked(unlink).mockRejectedValueOnce(failure);

    await expect(store.remove('chat')).rejects.toBe(failure);

    const reopened = new WebSessionStore(dir, false);
    expect(await reopened.load('chat')).toEqual(saved);
    expect(await readFile(events, 'utf8')).toBe('{}\n');

    await reopened.remove('chat');
    expect(await reopened.load('chat')).toBeNull();
    await expect(readFile(events)).rejects.toMatchObject({ code: 'ENOENT' });
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
