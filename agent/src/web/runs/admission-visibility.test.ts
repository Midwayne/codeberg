import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';

import { WebSessionStore } from '../sessions/store.js';
import { SearchRuns } from './manager.js';
import type { ChatGenerator, RunInput } from './types.js';

it('does not expose a discarded admission to a reconnecting reader', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'codeberg-pending-run-'));
  const sessions = new WebSessionStore(directory);
  const generate = vi.fn<ChatGenerator>();
  const runs = new SearchRuns(sessions, generate);
  const input: RunInput = {
    chatId: 'chat',
    requestId: 'request',
    messages: [{ id: 'question', role: 'user', parts: [{ type: 'text', text: 'Find auth' }] }],
  };

  let release!: () => void;
  const pending = new Promise<void>((resolve) => {
    release = resolve;
  });

  const write = vi.spyOn(sessions, 'upsert').mockImplementationOnce(async () => {
    await pending;
    throw new Error('disk unavailable');
  });

  const admission = runs.admit(input).catch((error: unknown) => error);

  try {
    await vi.waitFor(() => expect(write).toHaveBeenCalledOnce());

    expect(runs.activeRequest(input.chatId, input.requestId)).toBeUndefined();

    const reconnect = runs.findRequest(input.chatId, input.requestId);
    expect(await runs.findRequest('other', input.requestId)).toBeUndefined();

    release();
    expect(await admission).toMatchObject({ message: 'disk unavailable' });
    expect(await reconnect).toBeUndefined();
    expect(generate).not.toHaveBeenCalled();
  } finally {
    release();
    await admission;
    write.mockRestore();
    await runs.close();
    await rm(directory, { recursive: true, force: true });
  }
});
