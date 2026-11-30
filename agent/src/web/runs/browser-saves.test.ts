import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { AddressInfo } from 'node:net';
import type { Server } from 'node:http';
import { afterEach, expect, it } from 'vitest';
import { ToolLoopAgent } from 'ai';
import { MockLanguageModelV4 } from 'ai/test';
import { createWebServer } from '../server.js';
import { WebSessionStore } from '../sessions/store.js';

type Request = { method: string; path: string; body: Record<string, unknown> | undefined };

let server: Server | undefined;
let directory: string | undefined;

afterEach(async () => {
  server?.closeAllConnections();
  if (server) await new Promise<void>((resolve) => server!.close(() => resolve()));
  if (directory) await rm(directory, { recursive: true, force: true });
  server = undefined;
  directory = undefined;
});

/** The real browser chat, saving through the real session API of a real server run. */
async function browserChat(options: { reject?: (request: Request) => boolean; seed?: boolean } = {}) {
  // Exercise the browser package at runtime without importing it into the agent's build root.
  const { createWorkspaceChat } = await import('../../../web-ui/src/sessions/workspace-chat.js' as string);
  const { RunTransport } = await import('../../../web-ui/src/sessions/run-transport.js' as string);
  const { saveSession } = await import('../../../web-ui/src/lib/sessions.js' as string);

  directory = await mkdtemp(join(tmpdir(), 'codeberg-browser-saves-'));
  const sessions = new WebSessionStore(directory);
  const seeded = [{ id: 'u0', role: 'user' as const, parts: [{ type: 'text' as const, text: 'Find auth' }] },
    { id: 'a0', role: 'assistant' as const, parts: [{ type: 'text' as const, text: 'See src/auth.ts.' }] }];
  if (options.seed) await sessions.upsert({ id: 'chat', title: 'Find auth', messages: seeded, serverRunId: 'earlier' });
  const model = new MockLanguageModelV4({ doStream: async () => ({ stream: new ReadableStream({ start(controller) {
    controller.enqueue({ type: 'text-start', id: 'text' });
    controller.enqueue({ type: 'text-delta', id: 'text', delta: 'See src/auth.ts.' });
    controller.enqueue({ type: 'text-end', id: 'text' });
    controller.enqueue({ type: 'finish', finishReason: { unified: 'stop', raw: undefined },
      usage: { inputTokens: { total: 5, noCache: 5, cacheRead: 0, cacheWrite: 0 }, outputTokens: { total: 5, text: 5, reasoning: 0 } } });
    controller.close();
  } }) }) });

  server = createWebServer({ title: 'test', sessionStore: sessions, agent: new ToolLoopAgent({ model }) });
  await new Promise<void>((resolve) => server!.listen(0, '127.0.0.1', resolve));
  const base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;

  const requests: Request[] = [];
  const api: typeof fetch = async (url, init) => {
    const request = { method: init?.method ?? 'GET', path: new URL(String(url), base).pathname,
      body: typeof init?.body === 'string' ? JSON.parse(init.body) as Record<string, unknown> : undefined };
    requests.push(request);
    if (options.reject?.(request)) return new Response('unavailable', { status: 503 });

    return fetch(new URL(String(url), base), init);
  };

  const workspace = createWorkspaceChat({ id: 'chat', messages: options.seed ? seeded : [], transport: new RunTransport(api),
    serverOwned: true, origin: options.seed ? { saved: true, serverRun: true } : undefined,
    persist: (record: unknown) => saveSession(record, api) });

  return { workspace, sessions, requests };
}

it('uploads the transcript only until the server owns the chat, then leaves every save to the server', async () => {
  const { workspace, sessions, requests } = await browserChat();

  await workspace.chat.sendMessage({ text: 'Find auth' });
  await workspace.chat.sendMessage({ text: 'What calls it?' });
  await workspace.dispose();

  expect(requests.map(({ method, path }) => `${method} ${path}`)).toEqual([
    'PUT /api/sessions/chat', 'POST /api/chat',
    'POST /api/chat',
  ]);
  // The follow-up names the whole history but carries only the new question.
  const [, firstAnswer] = workspace.chat.messages;
  expect(requests[2]!.body?.history).toEqual(workspace.chat.messages.slice(0, 3).map((message: { id: string }) => message.id));
  expect(requests[2]!.body?.messages).toEqual([workspace.chat.messages[2]]);
  expect(requests[2]!.body?.messages).not.toContainEqual(firstAnswer);
  expect((await sessions.load('chat'))?.messages).toEqual(workspace.chat.messages);
  expect((await sessions.load('chat'))?.title).toBe('Find auth');
});

it('still saves the turn from the browser when the server never accepted it', async () => {
  const { workspace, sessions, requests } = await browserChat({ reject: ({ path }) => path === '/api/chat' });

  await workspace.chat.sendMessage({ text: 'Find auth' });
  await workspace.dispose();

  expect(requests.map(({ method, path }) => `${method} ${path}`)).toEqual([
    'PUT /api/sessions/chat', 'POST /api/chat', 'PUT /api/sessions/chat',
  ]);
  expect((await sessions.load('chat'))?.messages.map((message) => message.role)).toEqual(['user']);
});

it('sends a follow-up in a chat opened from a server-owned record without saving it first', async () => {
  const { workspace, sessions, requests } = await browserChat({ seed: true });

  await workspace.chat.sendMessage({ text: 'What calls it?' });
  await workspace.dispose();

  expect(requests.map(({ method, path }) => `${method} ${path}`)).toEqual(['POST /api/chat']);
  expect(requests[0]!.body).toMatchObject({ history: ['u0', 'a0', workspace.chat.messages[2]!.id] });
  expect(requests[0]!.body?.messages).toHaveLength(1);
  expect((await sessions.load('chat'))?.messages).toEqual(workspace.chat.messages);
  expect(workspace.chat.messages).toHaveLength(4);
});

it('regenerates an answer from history the server rebuilds out of its own copy', async () => {
  const { workspace, sessions, requests } = await browserChat({ seed: true });

  await workspace.chat.regenerate();
  await workspace.dispose();

  expect(requests[0]!.body).toMatchObject({ trigger: 'regenerate-message', history: ['u0'] });
  expect(workspace.chat.messages.map((message: { role: string }) => message.role)).toEqual(['user', 'assistant']);
  expect(workspace.chat.messages[1]!.id).not.toBe('a0');
  expect((await sessions.load('chat'))?.messages).toEqual(workspace.chat.messages);
});
