import type { LanguageModel, ToolLoopAgent } from 'ai';
import { MockLanguageModelV4 } from 'ai/test';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it, vi } from 'vitest';

import {
  ModelAgentPool,
  ReloadableAgentPool,
  boundLearningContext,
  createLearningGenerator,
  selectionAgentConfig,
} from './runtime.js';
import { flushLogs } from '../../core/log-writer.js';
import type { ModelSelection, ModelSettingsStore } from './settings.js';

describe('model runtime', () => {
  it('applies max effort to the selected background learning model', async () => {
    const model = new MockLanguageModelV4({
      doGenerate: async () => ({
        content: [{ type: 'text', text: 'ok' }],
        finishReason: { unified: 'stop', raw: undefined },
        usage: {
          inputTokens: { total: 1, noCache: 1, cacheRead: 0, cacheWrite: 0 },
          outputTokens: { total: 1, text: 1, reasoning: 0 },
        },
        warnings: [],
      }),
    });

    const settings = {
      current: async () => ({
        learning: { key: 'openai:high-context', effort: 'max' },
        models: [
          { key: 'openai:high-context', model: 'openai:gpt-5.6-sol', contextWindow: 128000 },
        ],
      }),
    } as ModelSettingsStore;

    await createLearningGenerator(settings, () => model).generate({
      system: 'extract',
      prompt: 'evidence',
    });
    expect(model.doGenerateCalls[0].providerOptions?.openai?.reasoningEffort).toBe('max');
    expect(model.doGenerateCalls[0].reasoning).toBeUndefined();
  });

  it('caps background learning input at the working window, not the full model window', async () => {
    const model = new MockLanguageModelV4({
      doGenerate: async () => ({
        content: [{ type: 'text', text: 'ok' }],
        finishReason: { unified: 'stop', raw: undefined },
        usage: {
          inputTokens: { total: 1, noCache: 1, cacheRead: 0, cacheWrite: 0 },
          outputTokens: { total: 1, text: 1, reasoning: 0 },
        },
        warnings: [],
      }),
    });

    const settings = {
      current: async () => ({
        learning: { key: 'anthropic:large', effort: 'provider-default' },
        models: [{ key: 'anthropic:large', model: 'anthropic:large', contextWindow: 1_000_000 }],
      }),
    } as ModelSettingsStore;

    const sent = () => JSON.stringify(model.doGenerateCalls.at(-1)!.prompt).length;
    const prompt = 'x'.repeat(900_000);

    await createLearningGenerator(settings, () => model).generate({ system: 'extract', prompt });

    // 200K working window -> about 100K tokens (400K chars) of input.
    expect(sent()).toBeLessThan(420_000);

    const widened = createLearningGenerator(settings, () => model, undefined, {
      CODEBERG_CONTEXT_BUDGET: '1000000',
    });
    await widened.generate({ system: 'extract', prompt });

    expect(sent()).toBeGreaterThan(900_000);
  });

  it('reuses a chat loop only for the same model, effort and context window', async () => {
    const build = vi.fn(async () => ({}) as ToolLoopAgent);
    const pool = new ModelAgentPool({ build });
    const alpha = {
      key: 'openai:alpha',
      model: 'openai:alpha',
      effort: 'low' as const,
      contextWindow: 50_000,
    };

    const beta = {
      key: 'openai:beta',
      model: 'openai:beta',
      effort: 'high' as const,
      contextWindow: 90_000,
    };

    expect(await pool.forSelection(alpha)).toBe(await pool.forSelection(alpha));
    await pool.forSelection(beta);
    await pool.forSelection({ ...alpha, contextWindow: 60_000 });
    await pool.forSelection({ ...alpha, inputs: ['text'] });
    await pool.forSelection({ ...alpha, inputs: ['text', 'vision'] });
    await pool.forSelection({ ...alpha, decisionModel: null });
    const routed = { ...alpha, decisionModel: {
      key: 'openai:decisions', model: 'gpt-6-luna', provider: 'openai', label: 'Decisions',
      api: 'openai' as const, endpoint: 'https://example.test/decisions', apiKeyEnv: 'OPENAI_API_KEY',
    } };
    expect(await pool.forSelection(routed)).toBe(await pool.forSelection(routed));
    await pool.forSelection({ ...routed, decisionModel: { ...routed.decisionModel, endpoint: 'https://new.test/decisions' } });
    expect(build).toHaveBeenCalledTimes(8);
    expect(build).toHaveBeenNthCalledWith(2, beta);
  });

  it('resolves the learning model and effort when each background job starts', async () => {
    let learning: ModelSelection = { key: 'openai:alpha', effort: 'low' };
    const settings = {
      current: async () => ({
        learning,
        models: [
          { key: 'openai:alpha', model: 'openai:alpha', contextWindow: 50_000 },
          { key: 'openai:beta', model: 'openai:beta', contextWindow: 90_000 },
        ],
      }),
    } as ModelSettingsStore;

    const models = new Map<string, MockLanguageModelV4>();
    const resolve = vi.fn((spec: string): LanguageModel => {
      const model = new MockLanguageModelV4({
        doGenerate: async () => ({
          content: [{ type: 'text', text: spec }],
          finishReason: { unified: 'stop', raw: undefined },
          usage: {
            inputTokens: { total: 1, noCache: 1, cacheRead: 0, cacheWrite: 0 },
            outputTokens: { total: 1, text: 1, reasoning: 0 },
          },
          warnings: [],
        }),
      });

      models.set(spec, model);

      return model;
    });

    const generator = createLearningGenerator(settings, resolve);
    expect(await generator.generate({ system: 'extract', prompt: 'first' })).toBe('openai:alpha');
    learning = { key: 'openai:beta', effort: 'high' };
    expect(await generator.generate({ system: 'extract', prompt: 'second' })).toBe('openai:beta');
    expect(resolve).toHaveBeenCalledWith('openai:beta');
    expect(models.get('openai:beta')?.doGenerateCalls[0].reasoning).toBe('high');
  });

  it('bounds oversized learning evidence to the selected context window', async () => {
    const model = new MockLanguageModelV4({
      doGenerate: async () => ({
        content: [{ type: 'text', text: 'ok' }],
        finishReason: { unified: 'stop', raw: undefined },
        usage: {
          inputTokens: { total: 1, noCache: 1, cacheRead: 0, cacheWrite: 0 },
          outputTokens: { total: 1, text: 1, reasoning: 0 },
        },
        warnings: [],
      }),
    });

    let learning: ModelSelection = { key: 'openai:compact', effort: 'none' };
    const settings = {
      current: async () => ({
        learning,
        models: [
          { key: 'openai:compact', model: 'openai:shared', contextWindow: 1024 },
          { key: 'openai:wide', model: 'openai:shared', contextWindow: 100000 },
        ],
      }),
    } as ModelSettingsStore;

    const generator = createLearningGenerator(settings, () => model);
    const prompt = {
      system: 'extract',
      prompt: `leading evidence ${'x'.repeat(20_000)} trailing correction`,
    };

    await generator.generate(prompt);
    const sent = JSON.stringify(model.doGenerateCalls[0].prompt);
    expect(sent.length).toBeLessThan(6_000);
    expect(sent).toContain('leading evidence');
    expect(sent).toContain('trailing correction');
    learning = { key: 'openai:wide', effort: 'none' };
    await generator.generate(prompt);
    expect(JSON.stringify(model.doGenerateCalls[1].prompt).length).toBeGreaterThan(20_000);
  });

  it('logs the selected model and the actual bounded extraction request', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'codeberg-model-trace-'));
    vi.stubEnv('CODEBERG_LOG_DIR', dir);
    try {
      const model = new MockLanguageModelV4({
        doGenerate: async () => ({
          content: [{ type: 'text', text: '{"action":"none","reason":"no quoted evidence"}' }],
          finishReason: { unified: 'stop', raw: undefined },
          usage: {
            inputTokens: { total: 1, noCache: 1, cacheRead: 0, cacheWrite: 0 },
            outputTokens: { total: 1, text: 1, reasoning: 0 },
          },
          warnings: [],
        }),
      });

      const settings = {
        current: async () => ({
          learning: { key: 'openai:test', effort: 'none' },
          models: [{ key: 'openai:test', model: 'openai:test', contextWindow: 1024 }],
        }),
      } as ModelSettingsStore;

      const prompt =
        '{"authoritative_attempt_id":"a1","interaction":{"attempts":[]},"current_source_observations":[]}';
      await createLearningGenerator(settings, () => model).generate({
        system: 'extract',
        prompt,
        traceId: 'job-1',
      });
      await flushLogs();
      const trace = (await readFile(join(dir, 'learning-agent-trace.log'), 'utf8'))
        .trim()
        .split('\n')
        .map((line) => JSON.parse(line));

      expect(trace).toMatchObject([
        { event: 'model_request', job_id: 'job-1', model: 'openai:test', prompt },
      ]);
    } finally {
      vi.unstubAllEnvs();
      await rm(dir, { recursive: true, force: true });
    }
  });

  it('keeps authoritative source evidence and valid JSON when compacting a long learning trajectory', () => {
    const input = JSON.stringify({
      authoritative_attempt_id: 'a2',
      authoritative_attempt: {
        user_query: 'Where does the value originate?',
        answer: 'Producer.ts',
        evidence_used: [
          { path: 'Producer.ts', symbol: 'produce', snippet: 'return inventoryAvailability' },
        ],
      },
      interaction: {
        attempts: [
          {
            attempt_id: 'a1',
            user_query: 'Where?',
            answer: 'old consumer '.repeat(1500),
            tools_invoked: [],
          },
          {
            attempt_id: 'a2',
            user_query: 'No, find producer',
            answer: 'Producer.ts',
            repositories: [{ path: 'inventory', commit: 'abc' }],
            tools_invoked: [
              {
                name: 'read_file',
                input: { path: 'Producer.ts' },
                output: { path: 'Producer.ts', body: 'return inventoryAvailability' },
              },
            ],
            trajectory: [{ payload: 'unrelated trace '.repeat(1000) }],
          },
        ],
        feedback: [
          { attempt_id: 'a1', label: 'not_useful' },
          { attempt_id: 'a2', label: 'solved' },
        ],
      },
      existing_artifacts: [{ category: 'flows', slug: 'origin', body: 'old entry '.repeat(1500) }],
    });

    const bounded = boundLearningContext(input, 'extract', 2400);
    const data = JSON.parse(bounded);
    expect(bounded.length).toBeLessThan(4800);
    expect(data).toMatchObject({
      truncated: true,
      authoritative_attempt_id: 'a2',
      authoritative_attempt: { evidence_used: [{ path: 'Producer.ts', symbol: 'produce' }] },
    });
    expect(data.interaction.attempts).toHaveLength(1);
    expect(data.interaction.attempts[0]).toMatchObject({
      attempt_id: 'a2',
      tools_invoked: [
        {
          name: 'read_file',
          output: { path: 'Producer.ts', body: 'return inventoryAvailability' },
        },
      ],
    });
    expect(bounded).not.toContain('old consumer old consumer');
    const tiny = JSON.parse(boundLearningContext(input, 'extract', 128));
    expect(tiny).toMatchObject({ insufficient_evidence: true, authoritative_attempt_id: 'a2' });
  });
});

it('reloads extensions for new turns and closes retired MCP connections only after old turns finish', async () => {
  const closed = [vi.fn(async () => undefined), vi.fn(async () => undefined)];
  let builds = 0;
  const pool = new ReloadableAgentPool(() => {
    const close = closed[builds++]!;

    return new ModelAgentPool({ build: async () => ({}) as ToolLoopAgent, close });
  });

  const choice = {
    key: 'openai:test',
    model: 'openai:test',
    effort: 'low' as const,
    contextWindow: 50000,
  };

  const first = await pool.acquire(choice, 0);
  const second = await pool.acquire(choice, 1);
  expect(closed[0]).not.toHaveBeenCalled();
  await first.release();
  await first.release();
  expect(closed[0]).toHaveBeenCalledTimes(1);
  await second.release();
  expect(closed[1]).not.toHaveBeenCalled();
  await pool.close();
  expect(closed[1]).toHaveBeenCalledTimes(1);
});

it('shares one new pool between simultaneous turns while a retired pool closes', async () => {
  let finishClose!: () => void;
  const close = vi.fn(
    () =>
      new Promise<void>((resolve) => {
        finishClose = resolve;
      }),
  );

  let builds = 0;
  const pool = new ReloadableAgentPool(
    () =>
      new ModelAgentPool({
        build: async () => ({}) as ToolLoopAgent,
        close: builds++ === 0 ? close : async () => undefined,
      }),
  );

  const choice = {
    key: 'openai:test',
    model: 'openai:test',
    effort: 'low' as const,
    contextWindow: 50000,
  };

  await (await pool.acquire(choice, 0)).release();
  const first = pool.acquire(choice, 1);
  const second = pool.acquire(choice, 1);
  await Promise.resolve();
  finishClose();
  const leases = await Promise.all([first, second]);
  expect(builds).toBe(2);
  expect(leases[0].agent).toBe(leases[1].agent);
  await Promise.all(leases.map((lease) => lease.release()));
  await pool.close();
});

it('declines oversized consolidation context instead of sending fragments of knowledge records', () => {
  const input = JSON.stringify({
    mode: 'consolidate_knowledge',
    artifacts: [{ body: 'important exception '.repeat(2000) }],
  });

  const bounded = JSON.parse(boundLearningContext(input, 'consolidate', 512));
  expect(bounded).toMatchObject({ mode: 'consolidate_knowledge', insufficient_evidence: true });
  expect(bounded.opening_context).toBeUndefined();
});

it('rebuilds chat tools when the search setting or its ready endpoint changes', async () => {
  const seen: NodeJS.ProcessEnv[] = [];
  const pool = new ReloadableAgentPool((env) => {
    seen.push(env!);

    return new ModelAgentPool({ build: async () => ({}) as ToolLoopAgent });
  });
  const choice = { key: 'test', model: 'openai:test', effort: 'low' as const, contextWindow: 50000 };

  for (const env of [
    { CODEBERG_WEB_SEARCH_USE: 'false', CODEBERG_SEARXNG_URL: '' },
    { CODEBERG_WEB_SEARCH_USE: 'true', CODEBERG_SEARXNG_URL: '' },
    { CODEBERG_WEB_SEARCH_USE: 'true', CODEBERG_SEARXNG_URL: 'http://127.0.0.1:49152' },
    { CODEBERG_WEB_SEARCH_USE: 'false', CODEBERG_SEARXNG_URL: '' },
  ]) {
    await (await pool.acquire(choice, JSON.stringify(env), env)).release();
  }

  expect(seen.map((env) => env.CODEBERG_WEB_SEARCH_USE)).toEqual(['false', 'true', 'true', 'false']);
  await pool.close();
});

it('keeps a detached tool connection alive after its foreground lease is released', async () => {
  const close = vi.fn(async () => undefined);
  const pool = new ReloadableAgentPool(() => new ModelAgentPool({ build: async () => ({}) as ToolLoopAgent, close }));
  const choice = { key: 'test', model: 'openai:test', effort: 'low' as const, contextWindow: 50000 };
  const lease = await pool.acquire(choice, 0);
  const releaseWork = lease.retain();
  await lease.release();
  await pool.close();
  expect(close).not.toHaveBeenCalled();

  await releaseWork();
  await releaseWork();
  expect(close).toHaveBeenCalledOnce();
});

it('releases the generation even when closing an evicted agent fails', async () => {
  const close = vi.fn(async () => undefined);
  const closeLoop = vi.fn(async () => {
    throw new Error('mcp close failed');
  });
  const pool = new ReloadableAgentPool(() => new ModelAgentPool({ build: async () => ({}) as ToolLoopAgent, closeLoop, close }));
  const choice = (index: number) => ({ key: `openai:m${index}`, model: 'openai:test', effort: 'low' as const, contextWindow: 50_000 });

  for (let index = 0; index < 5; index++) {
    const lease = await pool.acquire(choice(index), 0);
    await expect(lease.release()).resolves.toBeUndefined();
  }

  const newer = await pool.acquire(choice(0), 1);
  await newer.release();

  expect(closeLoop).toHaveBeenCalled();
  expect(close).toHaveBeenCalledTimes(1);
});

it('reserves diagram turns for the canvas and enables interactive answers on other turns', () => {
  const choice = { key: 'test', model: 'openai:test', effort: 'low' as const, contextWindow: 50000 };
  const deps = { daemonUrl: 'http://127.0.0.1:1', learning: false as const };

  expect(selectionAgentConfig(choice, deps)).toMatchObject({ canvas: false, interactiveAnswers: true });
  expect(selectionAgentConfig({ ...choice, diagrams: true }, deps)).toMatchObject({ canvas: true, interactiveAnswers: false });
});
