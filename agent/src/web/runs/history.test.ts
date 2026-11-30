import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { UIMessage } from 'ai';
import { afterEach, expect, it } from 'vitest';
import { WebSessionStore } from '../sessions/store.js';
import { restoreHistory } from './history.js';
import type { RunInput } from './types.js';

let directory: string | undefined;

afterEach(async () => {
  if (directory) await rm(directory, { recursive: true, force: true });
  directory = undefined;
});

const message = (id: string, role: UIMessage['role'], text = id): UIMessage => ({ id, role, parts: [{ type: 'text', text }] });

async function savedChat(serverRunId?: string) {
  directory = await mkdtemp(join(tmpdir(), 'codeberg-history-'));
  const sessions = new WebSessionStore(directory);
  await sessions.upsert({ id: 'chat', messages: [message('u1', 'user'), message('a1', 'assistant', 'server answer')],
    ...(serverRunId ? { serverRunId } : {}) });

  return sessions;
}

it('rebuilds the full history from saved messages and the new ones the browser sent', async () => {
  const sessions = await savedChat('run');
  const input: RunInput = { chatId: 'chat', requestId: 'r', history: ['u1', 'a1', 'u2'], messages: [message('u2', 'user')] };

  await restoreHistory(sessions, input);

  expect(input.messages).toEqual([message('u1', 'user'), message('a1', 'assistant', 'server answer'), message('u2', 'user')]);
  expect(input).not.toHaveProperty('history');
});

it.each([
  ['names a message neither side has', 'run', ['u1', 'a1', 'gone', 'u2']],
  ['targets a chat no server run owns', undefined, ['u1', 'a1', 'u2']],
])('asks for a reload when a compact request %s', async (_case, serverRunId, history) => {
  const sessions = await savedChat(serverRunId);
  const input: RunInput = { chatId: 'chat', requestId: 'r', history, messages: [message('u2', 'user')] };

  await expect(restoreHistory(sessions, input)).rejects.toMatchObject({ status: 409 });
});
