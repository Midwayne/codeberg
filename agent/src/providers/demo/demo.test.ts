import { generateText, jsonSchema, stepCountIs, streamText, tool } from 'ai';
import { describe, expect, it, vi } from 'vitest';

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
      system: 'Reply with the title inside <title> tags.',
      prompt: '- Where is search\n- How does indexing work',
    });

    expect(text).toBe('<title>How does indexing work</title>');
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
