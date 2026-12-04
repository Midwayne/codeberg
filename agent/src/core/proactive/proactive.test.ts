import { jsonSchema, tool, type ToolSet } from 'ai';
import { describe, expect, it, vi } from 'vitest';

import { backgroundContext, type BackgroundContext } from '../background/context.js';
import type { SleepInput } from '../background/sleep.js';
import type { BackgroundJob } from '../background/types.js';
import { DEFAULT_PROACTIVE_TOKENS, proactiveConfig } from './config.js';
import { MAX_NUDGES, withProactiveSleep } from './sleep.js';
import { noteStepOutput, noteTurnUsage } from './usage.js';

const options = { toolCallId: 'sleep', messages: [] };

function fixture(status: BackgroundJob['status'] = 'running', maxOutputTokens = 1000) {
  const sleep = vi.fn(async () => ({ sleeping: true, wake: { id: 'wake' } }));
  const get = vi.fn(async (chatId: string, id: string) => ({ chatId, id, status }) as BackgroundJob);
  const context = { chatId: 'chat', sourceRunId: 'turn', sleeping: false,
    jobs: { start: vi.fn(), get, list: vi.fn(), cancel: vi.fn() } } as BackgroundContext;

  const base: ToolSet = { sleep_agent: tool({ inputSchema: jsonSchema<object>({ type: 'object' }), execute: sleep }) };
  const tools = withProactiveSleep(base, { maxOutputTokens });

  const execute = tools.sleep_agent!.execute as unknown as (input: SleepInput, opts: typeof options) => Promise<unknown>;
  const call = (job_ids?: string[]) => backgroundContext.run(context, () =>
    execute({ prompt: 'Read the scan results', ...(job_ids ? { job_ids } : {}) }, options));
  const spend = (outputTokens: number) => backgroundContext.run(context, () => noteTurnUsage([{ usage: { outputTokens } }]));
  const streaming = (tokens: number) => backgroundContext.run(context, () => noteStepOutput(tokens));

  return { base, tools, sleep, call, spend, streaming };
}

describe('proactiveConfig', () => {
  it('is off unless opted in, and clamps the per-wait budget', () => {
    expect(proactiveConfig({})).toBeUndefined();
    expect(proactiveConfig({ CODEBERG_PROACTIVE_USE: 'true' })?.maxOutputTokens).toBe(DEFAULT_PROACTIVE_TOKENS);
    expect(proactiveConfig({ CODEBERG_PROACTIVE_USE: 'on', CODEBERG_PROACTIVE_TOKENS: '10' })?.maxOutputTokens).toBe(256);
    expect(proactiveConfig({ CODEBERG_PROACTIVE_USE: '1', CODEBERG_PROACTIVE_TOKENS: '999999' })?.maxOutputTokens).toBe(32_768);
  });
});

describe('withProactiveSleep', () => {
  it('leaves sleep_agent untouched when proactive compute is off', () => {
    const { base } = fixture();

    expect(withProactiveSleep(base, undefined)).toBe(base);
  });

  it('keeps the agent working on a running job until it spends the per-wait budget, then sleeps', async () => {
    const f = fixture();
    f.spend(200);

    const declined = await f.call(['job-1']) as { sleeping: boolean; proactive_tokens_left: number };
    expect(declined.sleeping).toBe(false);
    expect(declined.proactive_tokens_left).toBe(1000);
    expect(f.sleep).not.toHaveBeenCalled();

    // The step that opened the wait ends; the wait counts from its final usage.
    f.spend(300);
    f.spend(800);
    expect(await f.call(['job-1'])).toMatchObject({ sleeping: false, proactive_tokens_left: 500 });

    f.spend(1400);
    expect(await f.call(['job-1'])).toMatchObject({ sleeping: true });
    expect(f.sleep).toHaveBeenCalledOnce();
  });

  it('does not charge the wait for the step that opened it, even when its reasoning was hidden', async () => {
    const f = fixture();

    // Hidden reasoning streams almost nothing, then the step reports its real usage.
    f.streaming(10);
    expect(await f.call(['job-1'])).toMatchObject({ proactive_tokens_left: 1000 });
    f.spend(3000);

    expect(await f.call(['job-1'])).toMatchObject({ sleeping: false, proactive_tokens_left: 1000 });
  });

  it('keeps counting the wait across a restarted model loop, so the budget is never exceeded', async () => {
    const f = fixture();
    f.spend(3000);
    expect(await f.call(['job-1'])).toMatchObject({ proactive_tokens_left: 1000 });
    f.spend(3100);

    // A restarted loop reports only its own steps.
    f.spend(200);

    expect(await f.call(['job-1'])).toMatchObject({ sleeping: false, proactive_tokens_left: 800 });
  });

  it('counts a later step that asks to sleep, before its usage is final', async () => {
    const f = fixture();
    expect(await f.call(['job-1'])).toMatchObject({ sleeping: false, proactive_tokens_left: 1000 });
    f.spend(0);

    // The step now calling sleep has streamed past the budget; its usage arrives only after the call.
    f.streaming(3000);

    expect(await f.call(['job-1'])).toMatchObject({ sleeping: true });
  });

  it('replaces the in-flight estimate with the step usage once it is final', async () => {
    const f = fixture();
    expect(await f.call(['job-1'])).toMatchObject({ proactive_tokens_left: 1000 });
    f.spend(0);

    f.streaming(400);
    f.spend(300);

    expect(await f.call(['job-1'])).toMatchObject({ sleeping: false, proactive_tokens_left: 700 });
  });

  it('lets the agent sleep after a few nudges even with budget left', async () => {
    const f = fixture();

    for (let nudge = 0; nudge < MAX_NUDGES; nudge++) {
      expect(await f.call(['job-1'])).toMatchObject({ sleeping: false });
    }

    expect(await f.call(['job-1'])).toMatchObject({ sleeping: true });
  });

  it('points the agent at results instead of sleeping on jobs that already finished', async () => {
    const f = fixture('completed');

    expect(await f.call(['job-1'])).toMatchObject({ sleeping: false, proactive: expect.stringContaining('background_tool_status') });
    expect(f.sleep).not.toHaveBeenCalled();
  });

  it('sleeps as usual when the wake-up waits on no job', async () => {
    const f = fixture();

    expect(await f.call()).toMatchObject({ sleeping: true });
  });
});
