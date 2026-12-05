import { generateText, jsonSchema, stepCountIs, streamText, tool } from 'ai';
import type { LanguageModelV4CallOptions } from '@ai-sdk/provider';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { parseExtractionResponse } from '../../core/learning/knowledge-response.js';
import { EXTRACTION_SYSTEM } from '../../core/learning/knowledge-prompt.js';
import { CHAT_TITLE_SYSTEM } from '../../core/prompts/chat-title.js';
import { registerBuiltinProviders } from '../builtin.js';
import { demoFailure } from './answer.js';
import { demoModel } from './model.js';

describe('demo model', () => {
  it('greps for the longest word, then answers with the tool result', async () => {
    const grep = vi.fn(async (_input: { pattern: string }) => ({ matches: ['core/src/chunker.c:12'] }));

    const result = streamText({
      model: demoModel('agent', 0),
      prompt: 'Where is chunking implemented?',
      tools: { grep: tool({ inputSchema: jsonSchema<{ pattern: string }>({ type: 'object' }), execute: grep }) },
      stopWhen: stepCountIs(3),
    });

    const text = await result.text;

    expect(grep).toHaveBeenCalledOnce();
    expect(grep.mock.calls[0][0]).toMatchObject({ pattern: 'implemented' });
    expect(text).toContain('core/src/chunker.c:12');
    expect(await result.reasoningText).toBeTruthy();
  });

  it('titles a chat by its newest question, inside title tags', async () => {
    const { text } = await generateText({
      model: demoModel('agent', 0),
      system: CHAT_TITLE_SYSTEM,
      prompt: '- Where is search\n- How does indexing work',
    });

    expect(text).toBe('<title>How does indexing work</title>');
  });

  it('gives a chat reply when another system prompt mentions title tags', async () => {
    const { text } = await generateText({
      model: demoModel('agent', 0),
      system: 'Explain HTML tags such as <title> when asked.',
      prompt: 'How does indexing work',
    });

    expect(text).not.toMatch(/^<title>/);
  });

  it('fails when the question asks it to', async () => {
    const errors: unknown[] = [];

    const result = streamText({
      model: demoModel('agent', 0),
      prompt: 'please fail now',
      onError: ({ error }) => {
        errors.push(error);
      },
    });
    await result.consumeStream();

    expect(errors).toHaveLength(1);
    expect((errors[0] as Error).message).toBe(demoFailure());
  });
});

describe('demo thinking pause', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  /** Fake milliseconds between the reasoning opening and its first text. */
  async function thinkingTime(question: string): Promise<number> {
    const options = { prompt: [{ role: 'user', content: [{ type: 'text', text: question }] }] } as LanguageModelV4CallOptions;
    const reader = (await demoModel('agent', 10).doStream(options)).stream.getReader();

    while ((await reader.read()).value?.type !== 'reasoning-start') { /* read up to the reasoning */ }

    let arrived = false;
    void reader.read().then(() => {
      arrived = true;
    });

    let waited = 0;
    while (!arrived) {
      await vi.advanceTimersByTimeAsync(50);
      waited += 50;
    }

    return waited;
  }

  it('thinks before reasoning streams, and much longer when asked to think', async () => {
    vi.useFakeTimers();

    const usual = await thinkingTime('How does indexing work');
    const long = await thinkingTime('think about indexing');

    expect(usual).toBeGreaterThan(0);
    expect(long).toBeGreaterThan(usual * 5);
  });
});

describe('demo learning', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('takes seconds over knowledge extraction, then saves nothing', async () => {
    vi.useFakeTimers();

    let raw: string | undefined;
    void generateText({
      model: demoModel('agent', 20),
      system: `${EXTRACTION_SYSTEM}\nOnly use these enabled categories: architecture.`,
      prompt: '{"question":"Where is chunking?"}',
    }).then((result) => {
      raw = result.text;
    });

    // The header polls learning every 2 s, so the work must outlast a poll.
    await vi.advanceTimersByTimeAsync(2_500);
    expect(raw).toBeUndefined();

    await vi.advanceTimersByTimeAsync(5_000);
    expect(parseExtractionResponse(raw!)).toMatchObject({ action: 'none' });
  });
});

describe('demo provider registration', () => {
  it('registers only when CODEBERG_DEMO_AGENT is on', () => {
    const names = (flag: string | undefined) => {
      const registered: string[] = [];
      vi.stubEnv('CODEBERG_DEMO_AGENT', flag);
      registerBuiltinProviders({ register: (provider) => registered.push(provider.name) });

      return registered;
    };

    expect(names(undefined)).not.toContain('demo');
    expect(names('1')).toContain('demo');

    vi.unstubAllEnvs();
  });
});
