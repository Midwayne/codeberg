import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { AddressInfo } from 'node:net';

import { ToolLoopAgent, jsonSchema, tool } from 'ai';
import { MockLanguageModelV4 } from 'ai/test';

import { createWebServer } from '../../src/web/server.js';
import { WebSessionStore } from '../../src/web/sessions/store.js';
import { recordToolExecutions } from '../../src/core/runs/tools.js';
import { seededHistory } from './history.js';

/* The real web server with a scripted model: every turn makes one tool call, then answers. */
const historySize = Number(process.argv[2] ?? 200);
const directory = await mkdtemp(join(tmpdir(), 'codeberg-turn-bench-'));
const sessions = new WebSessionStore(directory);

await sessions.upsert({ id: 'chat', title: 'Bench chat', messages: seededHistory(historySize), serverRunId: 'seed' });

let step = 0;
const usage = { inputTokens: { total: 5, noCache: 5, cacheRead: 0, cacheWrite: 0 }, outputTokens: { total: 5, text: 5, reasoning: 0 } };

const model = new MockLanguageModelV4({ doStream: async () => {
  const call = step++ % 2 === 0;

  return { stream: new ReadableStream({ start(controller) {
    if (call) {
      controller.enqueue({ type: 'tool-call', toolCallId: `tool-${step}`, toolName: 'get_chunk', input: '{}' });
    } else {
      controller.enqueue({ type: 'text-start', id: 'text' });
      controller.enqueue({ type: 'text-delta', id: 'text', delta: 'See `src/auth.ts` for `authenticate()`.' });
      controller.enqueue({ type: 'text-end', id: 'text' });
    }

    controller.enqueue({ type: 'finish', finishReason: { unified: call ? 'tool-calls' : 'stop', raw: undefined }, usage });
    controller.close();
  } }) };
} });

const body = 'export function authenticate(token: string): boolean {\n  return verify(token);\n}\n'.repeat(50);
const tools = recordToolExecutions({
  get_chunk: tool({ inputSchema: jsonSchema({ type: 'object', properties: {} }), execute: async () => ({ path: 'src/auth.ts', body }) }),
});

const server = createWebServer({ title: 'bench', sessionStore: sessions, agent: new ToolLoopAgent({ model, tools }) });
await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));

process.on('message', async (message: { type: string }) => {
  if (message.type === 'cpu') {
    const cpu = process.cpuUsage();
    process.send!({ type: 'cpu', ms: (cpu.user + cpu.system) / 1000 });
  }

  if (message.type === 'stop') {
    server.closeAllConnections();
    await new Promise<void>((resolve) => server.close(() => resolve()));
    await rm(directory, { recursive: true, force: true });
    process.exit(0);
  }
});

process.send!({ type: 'ready', port: (server.address() as AddressInfo).port });
