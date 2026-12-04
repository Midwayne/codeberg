import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { MockLanguageModelV4 } from 'ai/test';
import { expect, it, vi } from 'vitest';
import { Agent } from '../agent.js';
import { backgroundContext } from '../background/context.js';
import type { BackgroundJob } from '../background/types.js';
import { DaemonClient } from '../client.js';
import { ContextStore } from '../context/store.js';
import { scheduleContext } from '../schedules/context.js';
import { webConfigFromEnv } from '../web/config.js';

/** Output tokens the mock model reports for each step. */
const STEP_TOKENS = [10, 300, 10, 10];

it('keeps the real agent loop working on a running job until the turn spends the budget', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'codeberg-proactive-loop-'));
  const daemon = new DaemonClient('http://unused.test');
  vi.spyOn(daemon, 'listTools').mockResolvedValue([]);

  let step = 0;
  const model = new MockLanguageModelV4({ doGenerate: async () => ({
    content: [{ type: 'tool-call', toolCallId: `sleep-${step}`, toolName: 'sleep_agent',
      input: JSON.stringify({ delay_seconds: 600, prompt: 'Read the scan', job_ids: ['job'] }) }],
    finishReason: { unified: 'tool-calls', raw: undefined },
    usage: { inputTokens: { total: 1, noCache: 1, cacheRead: 0, cacheWrite: 0 },
      outputTokens: { total: STEP_TOKENS[step++] ?? 10, text: 1, reasoning: 0 } }, warnings: [],
  }) });

  const agent = new Agent({ model, daemon, decisionModel: null, learning: false, promptHooks: [],
    env: { CODEBERG_HOME: directory, CODEBERG_PROACTIVE_USE: 'true', CODEBERG_PROACTIVE_TOKENS: '256' },
    context: ContextStore.open(join(directory, 'context')),
    mcp: { enabled: false, servers: [], files: [], warnings: [] }, web: webConfigFromEnv({ CODEBERG_WEB_USE: 'false' }) });

  const owner = { chatId: 'chat', sourceRunId: 'turn' };
  const scheduler = { create: vi.fn(async () => ({ id: 'wake' })), list: vi.fn(), cancel: vi.fn() };
  const jobs = { start: vi.fn(), get: vi.fn(async () => ({ ...owner, id: 'job', status: 'running' }) as BackgroundJob), list: vi.fn(), cancel: vi.fn() };

  try {
    await scheduleContext.run({ ...owner, scheduler }, () =>
      backgroundContext.run({ ...owner, jobs, sleeping: false }, () => agent.ask('Scan and explain')));

    // Step 1 is declined; step 2 brings the wait to 300 tokens, past the 256 budget, so its own sleep is allowed.
    expect(model.doGenerateCalls).toHaveLength(2);
    expect(scheduler.create).toHaveBeenCalledOnce();
  } finally {
    await agent.close();
    await rm(directory, { recursive: true, force: true });
  }
});
