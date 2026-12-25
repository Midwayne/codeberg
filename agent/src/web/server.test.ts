import type { UIMessage } from 'ai';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import type { ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { DatasetExample } from '../core/learning/datasets.js';
import { flushLogs } from '../core/log-writer.js';
import { LearningService } from '../core/learning/service.js';
import { ModelSettingsStore } from './model-selection/settings.js';
import { ResourceSettings } from './resources.js';
import {
  CHAT_PATH,
  CHAT_SEARCH_PATH,
  COMMANDS_PATH,
  META_PATH,
  SESSIONS_PATH,
  createWebServer,
  type ChatResponder,
  type WebServerOptions,
} from './server.js';
import { WebSessionStore } from './sessions/store.js';
import { formatWebTitle } from './title.js';

// `agent` is unused when `respond` is injected; cast a stub so the tests can
// drive routing without a live model.
const stubAgent = {} as WebServerOptions['agent'];

let baseUrl = '';
let close: (() => Promise<void>) | undefined;
const tempDirs: string[] = [];
const learningServices: LearningService[] = [];

async function start(opts: Partial<WebServerOptions> = {}): Promise<string> {
  const sessionStore = opts.sessionStore ?? tempSessionStore();
  const server = createWebServer({
    agent: stubAgent,
    title: 'test-title',
    sessionStore,
    resources: new ResourceSettings({
      home: sessionStore.dir,
      sessions: sessionStore,
      learning: opts.learning,
      env: {},
      monitor: {
        start() {},
        stop() {},
        invalidateDisk() {},
        read: () =>
          JSON.stringify({
            current: { memory: { usedBytes: process.memoryUsage().rss } },
            history: [],
          }),
      },
    }),
    ...opts,
  });

  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  const { port } = server.address() as AddressInfo;
  close = () =>
    new Promise<void>((resolve, reject) => server.close((err) => (err ? reject(err) : resolve())));
  baseUrl = `http://127.0.0.1:${port}`;

  return baseUrl;
}

function tempSessionStore(): WebSessionStore {
  const dir = mkdtempSync(join(tmpdir(), 'codeberg-web-sessions-'));
  tempDirs.push(dir);

  return new WebSessionStore(dir);
}

function tempLearning(): LearningService {
  const dir = mkdtempSync(join(tmpdir(), 'codeberg-learning-'));
  tempDirs.push(dir);
  const service = new LearningService({ root: dir });
  learningServices.push(service);

  return service;
}

async function reviewedCandidates(
  learning: LearningService,
  conversationId: string,
  path: string,
): Promise<DatasetExample[]> {
  await learning.store.recordSession(conversationId, [
    { id: 'u1', role: 'user', parts: [{ type: 'text', text: `Where is ${path} implemented?` }] },
    {
      id: 'a1',
      role: 'assistant',
      parts: [
        {
          type: 'dynamic-tool',
          toolName: 'search_code',
          toolCallId: 't1',
          state: 'output-available',
          input: { query: path },
          output: [{ path, snippet: 'export function calculate() {}' }],
        },
        { type: 'text', text: `It is implemented in ${path}.` },
      ],
    },
  ] as UIMessage[]);
  const attempt = (await learning.store.attempts()).find(
    (row) => row.conversation_id === conversationId,
  )!;
  await learning.store.recordFeedback({
    attemptId: attempt.attempt_id,
    rating: 3,
    label: 'solved',
  });

  return learning.datasets.extract(attempt.interaction_id);
}

function makeStaticRoot(): string {
  const dir = mkdtempSync(join(tmpdir(), 'codeberg-web-'));
  tempDirs.push(dir);
  writeFileSync(join(dir, 'index.html'), '<!doctype html><title>spa</title><div id=root></div>');
  mkdirSync(join(dir, 'assets'));
  writeFileSync(join(dir, 'assets', 'app-abc123.js'), "console.log('hi')");

  return dir;
}

afterEach(async () => {
  vi.unstubAllEnvs();
  await close?.();
  close = undefined;
  for (const service of learningServices.splice(0)) {
    service.stop();
    await service.waitForCurrent();
  }

  while (tempDirs.length) rmSync(tempDirs.pop()!, { recursive: true, force: true });
});

describe('web server', () => {
  it('exposes resource usage, previews cleanup, validates selections, and deletes only selected storage', async () => {
    const sessions = tempSessionStore();
    vi.stubEnv('CODEBERG_HOME', sessions.dir);
    await sessions.save({ id: 'old', title: 'old', createdAt: 1, updatedAt: 1, messages: [] });
    await start({ sessionStore: sessions });
    const usage = await fetch(baseUrl + '/api/settings/resources');
    expect(usage.status).toBe(200);
    expect((await usage.json()).current.memory.usedBytes).toBeGreaterThan(0);
    const preview = await fetch(baseUrl + '/api/settings/cleanup?olderThanDays=30');
    expect((await preview.json()).categories[0]).toMatchObject({ category: 'chats', count: 1 });
    const clean = (body: unknown, origin?: string) =>
      fetch(baseUrl + '/api/settings/cleanup', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', ...(origin ? { Origin: origin } : {}) },
        body: JSON.stringify(body),
      });

    expect((await clean({ categories: ['chats'], olderThanDays: -1 })).status).toBe(400);
    expect(
      (await clean({ categories: ['chats'], olderThanDays: 30 }, 'https://other.example')).status,
    ).toBe(403);
    expect((await clean({ categories: ['chats'], olderThanDays: 30 })).status).toBe(200);
    expect(await sessions.list()).toEqual([]);
    expect((await fetch(baseUrl + '/api/settings/resources', { method: 'PUT' })).status).toBe(405);
  });

  it('keeps cleanup blocked until a streaming response finishes even if its responder returns early', async () => {
    let finish: (() => void) | undefined;
    await start({
      respond: async (res) => {
        res.writeHead(200, { 'Content-Type': 'text/plain' });
        res.write('streaming');
        finish = () => res.end('done');
      },
    });
    const response = await fetch(baseUrl + CHAT_PATH, {
      method: 'POST',
      body: JSON.stringify({ messages: [] }),
    });

    try {
      const cleanup = await fetch(baseUrl + '/api/settings/cleanup', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ categories: ['chats'], olderThanDays: 0 }),
      });

      expect(cleanup.status).toBe(409);
    } finally {
      finish?.();
      await response.text();
    }
  });

  it('records chat turn completion and errors in agent.log without storing messages', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'codeberg-agent-log-'));
    tempDirs.push(dir);
    vi.stubEnv('CODEBERG_LOG_DIR', dir);
    await start({
      respond: async (res, messages) => {
        if (messages.includes('fail')) throw new Error('model unavailable');

        res.end('ok');
      },
    });
    const send = (messages: string[]) =>
      fetch(baseUrl + CHAT_PATH, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ messages }),
      });

    expect((await send(['private prompt'])).status).toBe(200);
    expect((await send(['fail'])).status).toBe(500);
    await flushLogs();
    const log = readFileSync(join(dir, 'agent.log'), 'utf8');
    expect(
      log
        .split('\n')
        .filter(Boolean)
        .map((line) => JSON.parse(line).event),
    ).toEqual(['turn_started', 'turn_completed', 'turn_started', 'turn_failed']);
    expect(log).not.toContain('private prompt');
    expect(log).toContain('model unavailable');
  });

  it('serves the embedded fallback page (no build) with the title substituted', async () => {
    await start();
    const res = await fetch(baseUrl + '/');
    const body = await res.text();

    expect(res.status).toBe(200);
    expect(res.headers.get('content-type')).toContain('text/html');
    expect(body).toContain('test-title');
    expect(body).toContain('id="messages"');
    expect(body).not.toContain('{{TITLE}}');
    // The command-menu regex must survive bundling with a single backslash, or
    // the fallback page's "/" autocomplete silently never opens.
    expect(body).toContain('/^\\/([a-zA-Z-]*)$/');
    expect(body).toContain('id="commands"');
    expect(body).toContain('id="files"');
    expect(body).toContain('input.addEventListener("paste"');
  });

  it('escapes the title to avoid HTML injection in the fallback page', async () => {
    await start({ title: '<script>"x"' });
    const body = await (await fetch(baseUrl + '/')).text();
    expect(body).toContain('&lt;script&gt;&quot;x&quot;');
    expect(body).not.toContain('<script>"x"');
  });

  it('persists independent UI model selections and binds each chat request to a snapshot', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'codeberg-models-'));
    tempDirs.push(dir);
    writeFileSync(
      join(dir, 'models.yml'),
      'providers:\n  openai:\n    models:\n      small:\n        model: alpha\n        context_window: 50000\n        efforts: [low, high]\n      large:\n        model: alpha\n        context_window: 90000\n        efforts: [none, low]\n        inputs: [text, vision]\n',
    );
    const models = new ModelSettingsStore({
      home: dir,
      defaultChat: { key: 'openai:small', effort: 'low' },
      defaultLearning: { key: 'openai:large', effort: 'none' },
    });

    const received: string[] = [];
    await start({
      modelSettings: models,
      respond: async (res, _messages, selected) => {
        received.push(
          `${selected?.key}:${selected?.model}:${selected?.effort}:${selected?.contextWindow}:${selected?.inputs?.join(',')}`,
        );
        res.end('ok');
      },
    });

    const initial = await (await fetch(`${baseUrl}/api/models`)).json();
    expect(initial.chat).toEqual({ key: 'openai:small', effort: 'low' });
    expect(initial.learning).toEqual({ key: 'openai:large', effort: 'none' });
    const send = () =>
      fetch(baseUrl + CHAT_PATH, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: '{"messages":[]}',
      });

    expect((await send()).status).toBe(200);
    const saved = await fetch(`${baseUrl}/api/models`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        chat: { key: 'openai:large', effort: 'low' },
        learning: { key: 'openai:small', effort: 'high' },
      }),
    });

    expect(saved.status).toBe(200);
    expect((await (await fetch(baseUrl + META_PATH)).json()).title).toMatch(/^Default: .*large/);
    expect((await send()).status).toBe(200);
    expect(received).toEqual([
      'openai:small:openai:alpha:low:50000:text',
      'openai:large:openai:alpha:low:90000:text,vision',
    ]);

    const invalid = await fetch(`${baseUrl}/api/models`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        chat: { key: 'openai:unlisted', effort: 'high' },
        learning: initial.learning,
      }),
    });

    expect(invalid.status).toBe(400);
    expect((await (await fetch(`${baseUrl}/api/models`)).json()).chat.key).toBe('openai:large');
  });

  it('runs a chat on its own model while it is listed and falls back to the default otherwise', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'codeberg-models-'));
    tempDirs.push(dir);
    writeFileSync(
      join(dir, 'models.yml'),
      'providers:\n  openai:\n    models:\n      small:\n        context_window: 50000\n        efforts: [low]\n      large:\n        context_window: 90000\n        efforts: [high]\n        inputs: [text, vision]\n',
    );

    const received: string[] = [];
    await start({
      modelSettings: new ModelSettingsStore({ home: dir, defaultChat: { key: 'openai:small', effort: 'low' }, defaultLearning: { key: 'openai:small', effort: 'low' } }),
      respond: async (res, _messages, selected) => {
        received.push(`${selected?.key}:${selected?.effort}:${selected?.contextWindow}`);
        res.end('ok');
      },
    });

    const send = (model?: unknown) => fetch(baseUrl + CHAT_PATH, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ messages: [], ...(model === undefined ? {} : { model }) }),
    });

    await send({ key: 'openai:large', effort: 'high' });
    await send();
    await send({ key: 'openai:large', effort: 'low' });
    await send({ key: 'openai:removed', effort: 'high' });

    expect(received).toEqual([
      'openai:large:high:90000',
      'openai:small:low:50000',
      'openai:small:low:50000',
      'openai:small:low:50000',
    ]);
  });

  it('requests a canvas agent only for a message sent with the Diagram toggle on', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'codeberg-models-'));
    tempDirs.push(dir);
    writeFileSync(join(dir, 'models.yml'), 'providers:\n  openai:\n    models:\n      small:\n        context_window: 50000\n        efforts: [low]\n');

    const received: Array<boolean | undefined> = [];
    await start({
      modelSettings: new ModelSettingsStore({ home: dir, defaultChat: { key: 'openai:small', effort: 'low' }, defaultLearning: { key: 'openai:small', effort: 'low' } }),
      respond: async (res, _messages, selected) => {
        received.push(selected?.diagrams);
        res.end('ok');
      },
    });

    const send = (metadata?: unknown) => fetch(baseUrl + CHAT_PATH, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ messages: [{ id: 'u1', role: 'user', parts: [{ type: 'text', text: 'Explain' }], ...(metadata ? { metadata } : {}) }] }),
    });

    await send({ codeberg: { diagram: true } });
    await send();

    expect(received).toEqual([true, undefined]);
  });

  it('passes supported files through and rejects unsupported inputs before running the agent', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'codeberg-models-'));
    tempDirs.push(dir);
    writeFileSync(
      join(dir, 'models.yml'),
      `providers:
  google:
    models:
      multi:
        context_window: 32000
        efforts: [none]
        inputs: [text, vision, audio, video, pdf]
      plain:
        context_window: 32000
        efforts: [none]
`,
    );
    const store = new ModelSettingsStore({
      home: dir,
      defaultChat: { key: 'google:multi', effort: 'none' },
      defaultLearning: { key: 'google:plain', effort: 'none' },
    });

    const respond = vi.fn(async (res: ServerResponse, _messages: unknown[]) => {
      res.end('ok');
    });
    await start({ modelSettings: store, respond });
    const send = (mediaType: string, url = `data:${mediaType};base64,AQID`) =>
      fetch(baseUrl + CHAT_PATH, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          messages: [
            {
              id: 'u1',
              role: 'user',
              parts: [
                { type: 'text', text: 'What is this?' },
                { type: 'file', mediaType, filename: 'sample', url },
              ],
            },
          ],
        }),
      });

    for (const mediaType of ['image/png', 'audio/mpeg', 'video/mp4', 'application/pdf']) {
      expect((await send(mediaType)).status).toBe(200);
    }

    expect(respond).toHaveBeenCalledTimes(4);
    expect(respond.mock.calls[0][1]).toMatchObject([
      { parts: [{ type: 'text' }, { type: 'file', mediaType: 'image/png' }] },
    ]);
    expect((await send('application/zip')).status).toBe(400);
    expect((await send('image/png', 'https://example.com/image.png')).status).toBe(400);
    await store.update({
      chat: { key: 'google:plain', effort: 'none' },
      learning: { key: 'google:plain', effort: 'none' },
    });
    expect((await send('image/png')).status).toBe(400);
    expect(respond).toHaveBeenCalledTimes(4);
  });

  it('omits learning routes and collection when the learning service is absent', async () => {
    await start({ sessionStore: tempSessionStore() });
    expect((await fetch(`${baseUrl}/api/learning/status`)).status).toBe(404);
    const saved = await fetch(`${baseUrl}${SESSIONS_PATH}/disabled`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ title: 'Works without learning', messages: [] }),
    });

    expect(saved.status).toBe(200);
    expect((await (await fetch(`${baseUrl}${SESSIONS_PATH}/disabled`)).json()).title).toBe(
      'Works without learning',
    );
  });

  it('shows only the model name and configured reasoning in both web headers', async () => {
    await start({
      title: formatWebTitle('openai:gpt-5.6-sol', 'high'),
    });

    expect(await (await fetch(baseUrl + META_PATH)).json()).toEqual({
      title: 'gpt-5.6-sol · reasoning: high',
      capabilities: { learning: false },
    });
    const html = await (await fetch(baseUrl + '/')).text();
    expect(html).toContain('<header>gpt-5.6-sol · reasoning: high</header>');
    expect(html).not.toContain('openai:');
    expect(html).not.toContain('127.0.0.1:48080');
  });

  it('labels an unset reasoning effort as the provider default', () => {
    expect(formatWebTitle('anthropic:claude-sonnet')).toBe(
      'claude-sonnet · reasoning: provider-default',
    );
  });

  it('serves the built-in slash-command catalog for autocomplete', async () => {
    await start();
    const res = await fetch(baseUrl + COMMANDS_PATH);
    expect(res.headers.get('content-type')).toContain('application/json');
    const commands = (await res.json()) as { trigger: string }[];
    expect(commands.some((c) => c.trigger === '/enhance')).toBe(true);
  });

  it('serves injected commands when provided', async () => {
    const commands = [{ trigger: '/x', title: 'X', summary: 's', description: 'd' }];
    await start({ commands });
    const res = await fetch(baseUrl + COMMANDS_PATH);
    expect(await res.json()).toEqual(commands);
  });

  it('404s unknown API routes (any method) but serves the app for other GETs', async () => {
    await start();
    // unknown API path / wrong method -> 404, not the SPA
    expect((await fetch(baseUrl + '/api/nope')).status).toBe(404);
    expect((await fetch(baseUrl + CHAT_PATH)).status).toBe(404); // GET on chat
    // unknown non-API GET -> serves the app (SPA fallback)
    expect((await fetch(baseUrl + '/some/route')).status).toBe(200);
    // unknown non-GET -> 404
    expect((await fetch(baseUrl + '/whatever', { method: 'PUT' })).status).toBe(404);
  });

  it('serves the built SPA and hashed assets when a build is present', async () => {
    const staticRoot = makeStaticRoot();
    await start({ staticRoot });

    const index = await fetch(baseUrl + '/');
    expect(await index.text()).toContain('<title>spa</title>');

    const asset = await fetch(baseUrl + '/assets/app-abc123.js');
    expect(asset.status).toBe(200);
    expect(asset.headers.get('content-type')).toContain('text/javascript');
    expect(asset.headers.get('cache-control')).toContain('immutable');
    expect(await asset.text()).toBe("console.log('hi')");

    // client-side route -> index.html (SPA fallback)
    const spa = await fetch(baseUrl + '/deep/link');
    expect(await spa.text()).toContain('<title>spa</title>');
  });

  it('blocks path traversal out of the static root', async () => {
    const staticRoot = makeStaticRoot();
    await start({ staticRoot });
    // encoded traversal should not escape the root; falls back to index.html
    const res = await fetch(baseUrl + '/..%2f..%2f..%2fetc%2fpasswd');
    const body = await res.text();
    expect(body).not.toContain('root:');
    expect(body).toContain('<title>spa</title>');
  });

  it('runs separate chat requests concurrently and keeps their responses isolated', async () => {
    const entered: string[] = [];
    const release = new Map<string, () => void>();
    const respond: ChatResponder = async (res, messages) => {
      const marker = String((messages[0] as { marker?: unknown } | undefined)?.marker);
      entered.push(marker);
      await new Promise<void>((resolve) => release.set(marker, resolve));
      res.end(`response-${marker}`);
    };

    await start({ respond });

    const post = (marker: string) =>
      fetch(baseUrl + CHAT_PATH, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ messages: [{ marker }] }),
      }).then((response) => response.text());

    const responseA = post('a');
    const responseB = post('b');

    await expect.poll(() => [...entered].sort()).toEqual(['a', 'b']);
    release.get('b')?.();
    release.get('a')?.();

    await expect(Promise.all([responseA, responseB])).resolves.toEqual([
      'response-a',
      'response-b',
    ]);
  });

  it('defaults to an empty message list on a malformed body', async () => {
    let received: unknown[] | undefined;
    const respond: ChatResponder = async (res, messages) => {
      received = messages;
      res.end('ok');
    };

    await start({ respond });

    await fetch(baseUrl + CHAT_PATH, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: 'not json',
    });

    expect(received).toEqual([]);
  });

  it('persists, lists, resumes, and deletes chat sessions', async () => {
    await start({ sessionStore: tempSessionStore() });
    const url = `${baseUrl}${SESSIONS_PATH}`;

    // Empty to begin with.
    expect(await (await fetch(url)).json()).toEqual([]);

    // Upsert a session (client owns id + messages).
    const messages = [
      {
        id: '1',
        role: 'user',
        parts: [{ type: 'text', text: 'how does auth work' }],
      },
      {
        id: '2',
        role: 'assistant',
        parts: [{ type: 'text', text: 'via tokens' }],
      },
    ];

    const put = await fetch(`${url}/abc123`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ title: 'auth', messages }),
    });

    expect(put.status).toBe(200);

    // It shows up in the list with a turn count.
    const list = await (await fetch(url)).json();
    expect(list).toHaveLength(1);
    expect(list[0]).toMatchObject({ id: 'abc123', title: 'auth', turns: 1 });

    // Resuming returns the messages verbatim.
    const record = await (await fetch(`${url}/abc123`)).json();
    expect(record.messages).toEqual(messages);

    // A branch records parentId; a later PUT without it keeps the lineage.
    const branchPut = await fetch(`${url}/child1`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        title: 'auth (branch)',
        messages,
        parentId: 'abc123',
      }),
    });

    expect(branchPut.status).toBe(200);
    const branched = await (await fetch(`${url}/child1`)).json();
    expect(branched.parentId).toBe('abc123');

    await fetch(`${url}/child1`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ title: 'auth (branch)', messages }),
    });
    expect((await (await fetch(`${url}/child1`)).json()).parentId).toBe('abc123');

    const listed = await (await fetch(url)).json();
    expect(listed.find((s: { id: string }) => s.id === 'child1')?.parentId).toBe('abc123');

    // Self-parent and invalid ids are ignored.
    await fetch(`${url}/child1`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ title: 'x', messages, parentId: 'child1' }),
    });
    expect((await (await fetch(`${url}/child1`)).json()).parentId).toBe('abc123');

    // Delete removes it.
    expect((await fetch(`${url}/abc123`, { method: 'DELETE' })).status).toBe(204);
    expect((await fetch(`${url}/child1`, { method: 'DELETE' })).status).toBe(204);
    expect(await (await fetch(url)).json()).toEqual([]);
  });

  it.each(['delete', 'cleanup'] as const)(
    'keeps saving an existing branch after parent %s',
    async (removal) => {
      const sessions = tempSessionStore();
      await start({ sessionStore: sessions });
      const url = `${baseUrl}${SESSIONS_PATH}`;
      const messages: UIMessage[] = [
        { id: 'u1', role: 'user', parts: [{ type: 'text', text: 'Initial question' }] },
      ];
      const put = (id: string, body: unknown) =>
        fetch(`${url}/${id}`, {
          method: 'PUT',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(body),
        });

      expect((await put('parent', { title: 'Parent', messages })).status).toBe(200);
      expect((await put('branch', { title: 'Branch', messages, parentId: 'parent' })).status).toBe(
        200,
      );
      const original = await sessions.load('branch');

      if (removal === 'delete') {
        expect((await fetch(`${url}/parent`, { method: 'DELETE' })).status).toBe(204);
      } else {
        const parent = await sessions.load('parent');
        await sessions.save({ ...parent!, updatedAt: 1 });
        expect(
          (
            await fetch(baseUrl + '/api/settings/cleanup', {
              method: 'POST',
              headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({ categories: ['chats'], olderThanDays: 30 }),
            })
          ).status,
        ).toBe(200);
      }

      expect(await sessions.load('parent')).toBeNull();

      const updatedMessages: UIMessage[] = [
        ...messages,
        { id: 'u2', role: 'user', parts: [{ type: 'text', text: 'Continue the branch' }] },
      ];

      expect(
        (
          await put('branch', {
            title: 'Updated branch',
            messages: updatedMessages,
            parentId: 'parent',
          })
        ).status,
      ).toBe(200);
      expect(await (await fetch(`${url}/branch`)).json()).toMatchObject({
        title: 'Updated branch',
        messages: updatedMessages,
        parentId: 'parent',
        createdAt: original!.createdAt,
      });
    },
  );

  it('rejects missing parents when creating a branch or changing its lineage', async () => {
    const sessions = tempSessionStore();
    await start({ sessionStore: sessions });
    const url = `${baseUrl}${SESSIONS_PATH}`;
    const put = (id: string, parentId?: string) =>
      fetch(`${url}/${id}`, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ title: id, messages: [], parentId }),
      });

    expect((await put('new-branch', 'missing')).status).toBe(404);
    expect(await sessions.load('new-branch')).toBeNull();
    expect((await put('parent')).status).toBe(200);
    expect((await put('branch', 'parent')).status).toBe(200);
    const original = await sessions.load('branch');
    expect((await put('branch', 'missing')).status).toBe(404);
    expect(await sessions.load('branch')).toEqual(original);
  });

  it('saves, validates, and clears a chat-specific model through the session routes', async () => {
    await start({ sessionStore: tempSessionStore() });
    const url = `${baseUrl}${SESSIONS_PATH}/chat`;
    const send = (method: string, body: unknown) =>
      fetch(url, { method, headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
    const model = { key: 'openai:large', effort: 'high' };

    expect((await send('PUT', { title: 'Chat', messages: [], model })).status).toBe(200);
    expect((await (await fetch(url)).json()).model).toEqual(model);

    expect((await send('PUT', { title: 'Chat', messages: [], model: { key: 'openai:large', effort: 'loud' } })).status).toBe(400);
    expect((await send('PATCH', { model: { key: 'openai:large', effort: 'loud' } })).status).toBe(400);
    expect((await (await fetch(url)).json()).model).toEqual(model);
    expect((await send('PATCH', { model: null })).status).toBe(200);
    expect(await (await fetch(url)).json()).not.toHaveProperty('model');
  });

  it('pins, archives, searches message text across all chats, and preserves flags when prompting again', async () => {
    let prompted: unknown[] | undefined;
    await start({
      sessionStore: tempSessionStore(),
      respond: async (res, messages) => {
        prompted = messages;
        res.end('ok');
      },
    });
    const url = `${baseUrl}${SESSIONS_PATH}`;
    const put = (id: string, title: string, text: string, answer?: string) =>
      fetch(`${url}/${id}`, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          title,
          messages: [
            { id: 'u', role: 'user', parts: [{ type: 'text', text }] },
            ...(answer
              ? [{ id: 'a', role: 'assistant', parts: [{ type: 'text', text: answer }] }]
              : []),
          ],
        }),
      });

    const patch = (id: string, body: unknown) =>
      fetch(`${url}/${id}`, {
        method: 'PATCH',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(body),
      });

    await put('first', 'First chat', 'Searchable secret phrase');
    await put('second', 'Other chat', 'Something else', 'The unique answer is here');
    expect((await patch('first', { pinned: true, archived: true })).status).toBe(200);
    expect((await patch('second', { pinned: true })).status).toBe(200);

    expect((await patch('second', { title: '  Other   chat  ' })).status).toBe(200);
    expect((await patch('second', { title: '   ' })).status).toBe(400);
    expect((await patch('second', { title: 'x'.repeat(201) })).status).toBe(400);
    expect((await patch('second', { title: 7 })).status).toBe(400);
    expect((await patch('missing', { title: 'Nope' })).status).toBe(404);
    await put('second', 'Derived title', 'Something else', 'The unique answer is here');

    const results = await (await fetch(`${url}?q=SECRET%20phrase`)).json();
    expect(results.map((item: { id: string }) => item.id)).toEqual(['first']);
    expect(results[0]).toMatchObject({ pinned: true, archived: true });
    const hits = await (await fetch(`${baseUrl}${CHAT_SEARCH_PATH}?q=secret%20phrase`)).json();
    expect(hits).toMatchObject([
      {
        id: 'first',
        messageId: 'u',
        role: 'user',
        archived: true,
        snippet: 'Searchable secret phrase',
      },
    ]);
    expect(
      (await (await fetch(`${baseUrl}${CHAT_SEARCH_PATH}?q=other%20chat`)).json())[0],
    ).toMatchObject({ id: 'second', role: 'title' });
    expect(
      (await (await fetch(`${baseUrl}${CHAT_SEARCH_PATH}?q=unique%20answer`)).json())[0],
    ).toMatchObject({
      id: 'second',
      messageId: 'a',
      role: 'assistant',
      snippet: 'The unique answer is here',
    });
    expect(
      (await (await fetch(`${baseUrl}${CHAT_SEARCH_PATH}?q=&scope=pinned-chats`)).json()).map((item: { id: string }) => item.id),
    ).toEqual(['second', 'first']);
    expect((await fetch(`${baseUrl}${CHAT_SEARCH_PATH}?q=x&scope=starred`)).status).toBe(400);
    expect(
      (await (await fetch(`${url}?q=other%20chat`)).json()).map((item: { id: string }) => item.id),
    ).toEqual(['second']);
    expect((await (await fetch(url)).json()).map((item: { id: string }) => item.id)).toContain(
      'first',
    );

    const archived = await (await fetch(`${url}/first`)).json();
    expect(
      (
        await fetch(baseUrl + CHAT_PATH, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ messages: archived.messages }),
        })
      ).status,
    ).toBe(200);
    expect(prompted).toEqual(archived.messages);
    await put('first', 'First chat', 'Searchable secret phrase and a new prompt');
    expect(await (await fetch(`${url}/first`)).json()).toMatchObject({
      pinned: true,
      archived: true,
    });

    expect((await patch('first', { pinned: false, archived: false })).status).toBe(200);
    expect(await (await fetch(`${url}/first`)).json()).toMatchObject({
      pinned: false,
      archived: false,
    });
    expect((await patch('missing', { pinned: true })).status).toBe(404);
    expect((await patch('first', { messages: [] })).status).toBe(400);
    expect((await patch('first', { archived: 'yes' })).status).toBe(400);
    expect((await patch('first', { read: true })).status).toBe(200);
    expect((await patch('first', { read: false })).status).toBe(400);
    expect((await patch('missing', { read: true })).status).toBe(404);
  });

  it('404s a missing session and 400s a traversal id', async () => {
    await start({ sessionStore: tempSessionStore() });
    expect((await fetch(`${baseUrl}${SESSIONS_PATH}/missing`)).status).toBe(404);
    // encoded `../` id is rejected before it can reach the filesystem
    expect((await fetch(`${baseUrl}${SESSIONS_PATH}/..%2f..%2fetc`)).status).toBe(400);
  });

  it('durably appends editable feedback and queues solved knowledge extraction', async () => {
    const learning = tempLearning();
    await start({ sessionStore: tempSessionStore(), learning });
    const messages = [
      { id: 'u1', role: 'user', parts: [{ type: 'text', text: 'Where is X produced?' }] },
      { id: 'a1', role: 'assistant', parts: [{ type: 'text', text: 'Builder.build produces X.' }] },
    ];

    await fetch(`${baseUrl}${SESSIONS_PATH}/conversation1`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ title: 'X', messages }),
    });
    const solved = await fetch(`${baseUrl}/api/learning/feedback`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        conversation_id: 'conversation1',
        message_id: 'a1',
        rating: 3,
        label: 'solved',
      }),
    });

    expect(solved.status).toBe(201);
    const solvedBody = await solved.json();
    expect(solvedBody.jobStatus).toBe('pending');

    const changed = await fetch(`${baseUrl}/api/learning/feedback`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        conversation_id: 'conversation1',
        message_id: 'a1',
        rating: 1,
        label: 'partially_useful',
        reason: 'scheduled orders differ',
      }),
    });

    expect(changed.status).toBe(201);
    const events = await learning.store.events();
    const feedback = events.flatMap((event) =>
      event.type === 'feedback_recorded' ? [event.feedback] : [],
    );
    expect(feedback).toHaveLength(2);
    expect(feedback[1].supersedes_feedback_id).toBe(feedback[0].feedback_id);

    const params = new URLSearchParams({ conversation_id: 'conversation1', message_id: 'a1' });
    const current = await (await fetch(`${baseUrl}/api/learning/feedback?${params}`)).json();
    expect(current.label).toBe('partially_useful');

    const conversation = new URLSearchParams({ conversation_id: 'conversation1' });
    const ratings = await (await fetch(`${baseUrl}/api/learning/feedback?${conversation}`)).json();
    expect(Object.keys(ratings)).toEqual(['a1']);
    expect(ratings.a1.label).toBe('partially_useful');
  });

  it('reports idle execution without enumerating queued or completed job records for the header', async () => {
    const learning = tempLearning();
    await learning.queue.enqueueDataset('queued');
    const counts = vi.spyOn(learning.queue, 'counts');
    const list = vi.spyOn(learning.queue, 'list');
    await start({ learning });
    const response = await fetch(`${baseUrl}/api/learning/status?view=activity`);
    expect(response.headers.get('cache-control')).toBe('no-store');
    expect(await response.json()).toEqual({ working: false });
    expect(counts).not.toHaveBeenCalled();
    expect(list).not.toHaveBeenCalled();
    const full = await fetch(`${baseUrl}/api/learning/status`);
    expect(await full.json()).toMatchObject({ pending: 1, active: 1, working: false });
  });

  it('reviews current dataset candidates for training, evaluation, and dismissal with useful progress counts', async () => {
    const learning = tempLearning();
    await start({ learning });
    const first = await reviewedCandidates(learning, 'first', 'src/First.ts');
    const second = await reviewedCandidates(learning, 'second', 'src/Second.ts');
    const third = await reviewedCandidates(learning, 'third', 'src/Third.ts');
    const post = (id: string, body: unknown) =>
      fetch(`${baseUrl}/api/learning/review/${id}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(body),
      });

    const initial = await (await fetch(`${baseUrl}/api/learning/review`)).json();
    expect(initial.stats).toMatchObject({
      ready: first.length + second.length + third.length,
      training: 0,
      eval: 0,
      dismissed: 0,
    });
    expect(initial.candidates).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          id: first[0].id,
          query: 'Where is src/First.ts implemented?',
          kind: first[0].kind,
          eligible: true,
        }),
      ]),
    );
    expect(JSON.stringify(initial)).not.toContain('successful_trajectory');

    const sft = first.find((row) => row.kind === 'sft')!;
    expect((await post(sft.id, { decision: 'training' })).status).toBe(201);
    expect((await post(sft.id, { decision: 'training' })).status).toBe(409);
    const retrieval = second.find((row) => row.kind === 'retrieval')!;
    expect((await post(retrieval.id, { decision: 'eval' })).status).toBe(400);
    expect(
      (await post(retrieval.id, { decision: 'eval', oracle: { files: ['src/Second.ts'] } })).status,
    ).toBe(201);
    expect((await post(third[0].id, { decision: 'dismiss' })).status).toBe(201);
    expect((await post(third[0].id, { decision: 'dismiss' })).status).toBe(409);
    expect((await post(third[0].id, { decision: 'training' })).status).toBe(409);
    expect((await post('bad-id', { decision: 'dismiss' })).status).toBe(400);
    expect(
      (await (await fetch(`${baseUrl}/api/learning/review/${sft.id}`)).json()).payload.answer,
    ).toContain('src/First.ts');

    const result = await (await fetch(`${baseUrl}/api/learning/review`)).json();
    expect(result.stats).toMatchObject({
      training: 1,
      eval: 1,
      dismissed: 1,
      ready: first.length + second.length + third.length - 3,
    });
    expect(result.candidates.find((row: { id: string }) => row.id === sft.id).state).toBe(
      'training',
    );
    expect((await learning.datasets.active('training')).map((row) => row.id)).toContain(sft.id);
    expect((await learning.datasets.active('eval')).map((row) => row.id)).toContain(retrieval.id);
  });

  it('shows superseded candidate revisions as outdated and prevents approval', async () => {
    const learning = tempLearning();
    await start({ learning });
    const examples = await reviewedCandidates(learning, 'old-review', 'src/Old.ts');
    const attempt = (await learning.store.attempts())[0];
    await learning.store.recordFeedback({
      attemptId: attempt.attempt_id,
      rating: 1,
      label: 'partially_useful',
    });

    const view = await (await fetch(`${baseUrl}/api/learning/review`)).json();
    expect(view.stats).toMatchObject({ total: examples.length, ready: 0, stale: examples.length });
    expect(view.candidates[0]).toMatchObject({ state: 'stale', eligible: false });
    const res = await fetch(`${baseUrl}/api/learning/review/${examples[0].id}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ decision: 'training' }),
    });

    expect(res.status).toBe(409);
  });
});

it('updates learning settings live, validates patches, and retains settings access while paused', async () => {
  const learning = tempLearning();
  await start({ learning });
  const update = (patch: unknown) =>
    fetch(`${baseUrl}/api/learning/settings`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(patch),
    });

  expect((await update({ knowledge: false, evals: false })).status).toBe(200);
  expect(await (await fetch(`${baseUrl}/api/learning/settings`)).json()).toMatchObject({
    knowledge: false,
    evals: false,
    history: true,
  });
  expect((await update({ history: 'false' })).status).toBe(400);
  expect((await update({ enabled: false })).status).toBe(200);
  expect((await (await fetch(`${baseUrl}/api/meta`)).json()).capabilities.learning).toBe(false);
  expect(
    (
      await fetch(`${baseUrl}/api/learning/feedback`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: '{}',
      })
    ).status,
  ).toBe(409);
  expect((await update({ enabled: true })).status).toBe(200);
  expect((await (await fetch(`${baseUrl}/api/meta`)).json()).capabilities.learning).toBe(true);
});
it('blocks evaluation promotion when evaluations are off, preserving candidates for later', async () => {
  const learning = tempLearning();
  const examples = await reviewedCandidates(learning, 'review-paused', 'src/Example.ts');
  await learning.updateSettings({ evals: false });
  await start({ learning });
  const response = await fetch(`${baseUrl}/api/learning/review/${examples[0]!.id}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ decision: 'eval', oracle: { files: ['src/Example.ts'] } }),
  });

  expect(response.status).toBe(409);
  expect(await learning.datasets.list('eval')).toEqual([]);
  expect((await learning.datasets.list('candidates')).length).toBeGreaterThan(0);
});
