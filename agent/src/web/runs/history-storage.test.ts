import { mkdir, mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, expect, it } from 'vitest';
import type { UIMessage } from 'ai';

import { RunJournal } from './journal.js';
import type { RunRecord } from './types.js';

const dirs: string[] = [];

afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function chatRuns(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), 'codeberg-run-history-'));
  dirs.push(dir);

  return join(dir, '.runs', 'chat');
}

function user(id: string, text: string): UIMessage {
  return { id, role: 'user', parts: [{ type: 'text', text }] };
}

function record(id: string, messages: UIMessage[]): RunRecord {
  return { chatId: 'chat', requestId: id, id, fingerprint: 'f', status: 'completed', createdAt: 1, messages };
}

it('stores a history shared by several runs once and reads it back in order', async () => {
  const root = await chatRuns();
  const history = [user('u1', 'first'), user('u2', 'second')];
  await new RunJournal(join(root, 'run1')).create(record('run1', history.slice(0, 1)));
  await new RunJournal(join(root, 'run2')).create(record('run2', history));

  expect(await readdir(join(root, '.messages'))).toHaveLength(2);
  const saved = JSON.parse(await readFile(join(root, 'run2', 'run.json'), 'utf8')) as RunRecord;
  expect(saved.messages).toBeUndefined();
  expect(saved.messageRefs).toHaveLength(2);

  const journal = new RunJournal(join(root, 'run2'));
  const loaded = (await journal.read())!.record;
  expect(loaded.messages).toBeUndefined();
  expect(await journal.history(loaded)).toEqual(history);
});

it('rewrites a run saved with its history inline and keeps the history', async () => {
  const root = await chatRuns();
  const history = [user('u1', 'old format')];
  await mkdir(join(root, 'old'), { recursive: true });
  await writeFile(join(root, 'old', 'run.json'), JSON.stringify(record('old', history)));

  const journal = new RunJournal(join(root, 'old'));
  const loaded = (await journal.read())!.record;

  expect(await journal.history(loaded)).toEqual(history);
  const saved = JSON.parse(await readFile(join(root, 'old', 'run.json'), 'utf8')) as RunRecord;
  expect(saved.messages).toBeUndefined();
  expect(saved.messageRefs).toHaveLength(1);
});

it.skipIf(!process.env.CODEBERG_AGENT_WORKER)('recovers identical large tool results from one durable payload', async () => {
  const directory = join(await chatRuns(), 'run');
  const journal = new RunJournal(directory);
  await journal.create(record('run', []));
  const output = { body: 'x'.repeat(120000) };
  for (const id of ['first', 'second']) {
    await journal.append({ kind: 'tool', name: 'read_file', id, output, state: 'completed' });
  }
  await journal.close();

  expect(await readdir(join(directory, '.outputs'))).toHaveLength(1);
  expect((await readFile(join(directory, 'events.jsonl'))).length).toBeLessThan(1024);
  const restored = await new RunJournal(directory).read();
  expect(restored?.entries).toMatchObject([{ id: 'first', output }, { id: 'second', output }]);
});

it('rejects a shared history file replaced by another valid message', async () => {
  const root = await chatRuns();
  const journal = new RunJournal(join(root, 'run'));
  await journal.create(record('run', [user('u1', 'original')]));

  const loaded = (await journal.read())!.record;
  const path = join(root, '.messages', `${loaded.messageRefs![0]}.json`);
  await writeFile(path, JSON.stringify(user('u1', 'changed')));

  await expect(journal.history(loaded)).rejects.toThrow(/damaged/i);
});

it('rejects malformed history references before opening a message', async () => {
  const root = await chatRuns();
  const journal = new RunJournal(join(root, 'run'));
  const stored = { ...record('run', []), messages: undefined, messageRefs: ['short'] };

  await expect(journal.history(stored)).rejects.toThrow(/invalid/i);
});

it('rejects a null message list instead of silently restoring an empty history', async () => {
  const root = await chatRuns();
  const directory = join(root, 'run');
  const journal = new RunJournal(directory);
  await journal.create(record('run', [user('u1', 'original')]));

  const stored = { ...record('run', []), messages: undefined, messageRefs: null };
  await writeFile(join(directory, 'run.json'), JSON.stringify(stored));

  const loaded = (await journal.read())!.record;
  await expect(journal.history(loaded)).rejects.toThrow(/invalid/i);
});
