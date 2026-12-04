import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { MockLanguageModelV4 } from 'ai/test';
import { expect, it, vi } from 'vitest';

import { Agent } from '../../agent.js';
import { DaemonClient } from '../../client.js';
import { ContextStore } from '../../context/store.js';
import { webConfigFromEnv } from '../../web/config.js';
import { LearningService } from '../service.js';
import { CodebaseLearningsStore } from './store.js';

it('sends saved codebase learnings to the chat model only while the switch is on', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'codebase-chat-'));
  const daemon = new DaemonClient('http://unused.test');
  vi.spyOn(daemon, 'listTools').mockResolvedValue([]);

  const root = join(directory, 'learning');
  const learning = new LearningService({ root });
  await new CodebaseLearningsStore(root).write({ status: 'ready', updated_at: '', studied_at: '2026-12-01T00:00:00.000Z',
    notes: 'Payments retry in src/retry.ts', repositories: [{ path: '/repo', commit: 'abc' }] });

  const model = new MockLanguageModelV4({ doGenerate: async () => ({
    content: [{ type: 'text', text: 'ok' }], finishReason: { unified: 'stop', raw: undefined },
    usage: { inputTokens: { total: 1, noCache: 1, cacheRead: 0, cacheWrite: 0 }, outputTokens: { total: 1, text: 1, reasoning: 0 } }, warnings: [],
  }) });
  const agent = (on: boolean) => new Agent({ model, daemon, decisionModel: null, learning, promptHooks: [],
    env: { CODEBERG_HOME: directory, CODEBERG_LEARNING_USE: String(on) }, context: ContextStore.open(join(directory, `context-${on}`)),
    mcp: { enabled: false, servers: [], files: [], warnings: [] }, web: webConfigFromEnv({ CODEBERG_WEB_USE: 'false' }) });

  try {
    await learning.initialize();
    const off = agent(false);
    await off.ask('Where do retries happen?');
    await off.close();

    await learning.updateSettings({ codebaseLearnings: true });
    const on = agent(true);
    await on.ask('Where do retries happen?');
    await on.close();

    expect(JSON.stringify(model.doGenerateCalls[0]!.prompt)).not.toContain('Payments retry in src/retry.ts');
    expect(JSON.stringify(model.doGenerateCalls[1]!.prompt)).toContain('Payments retry in src/retry.ts');
  } finally {
    learning.stop();
    await rm(directory, { recursive: true, force: true });
  }
});
