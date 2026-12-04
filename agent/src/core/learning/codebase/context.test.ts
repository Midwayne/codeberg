import type { ModelMessage } from 'ai';
import { expect, it } from 'vitest';

import { totalTokens } from '../../history-tokens.js';
import { fitStudyContext } from './context.js';

function read(id: string, text: string): ModelMessage[] {
  return [
    { role: 'assistant', content: [{ type: 'tool-call', toolCallId: id, toolName: 'read_file', input: { path: `${id}.ts` } }] },
    { role: 'tool', content: [{ type: 'tool-result', toolCallId: id, toolName: 'read_file', output: { type: 'text', value: text } }] },
  ];
}

it('drops the oldest tool results first until the study fits, keeping every call and the newest result', () => {
  const messages: ModelMessage[] = [{ role: 'user', content: 'Study' }, ...read('a', 'A'.repeat(8000)), ...read('b', 'B'.repeat(8000)), ...read('c', 'C'.repeat(8000))];

  const fitted = fitStudyContext(messages, totalTokens(messages) - 1000);
  const text = JSON.stringify(fitted);

  expect(totalTokens(fitted)).toBeLessThanOrEqual(totalTokens(messages) - 1000);
  expect(text).not.toContain('AAAA');
  expect(text).toContain('BBBB');
  expect(text).toContain('CCCC');
  expect(text).toContain('a.ts');
  expect(fitStudyContext(messages, totalTokens(messages))).toEqual(messages);
});

it('omits the newest result too while the study is still over the limit without older ones', () => {
  const messages: ModelMessage[] = [
    { role: 'user', content: 'Study' },
    { role: 'assistant', content: 'R'.repeat(8000) },
    ...read('a', 'A'.repeat(4000)),
    ...read('b', 'B'.repeat(4000)),
  ];
  const newest = totalTokens([messages.at(-1)!]);

  const text = JSON.stringify(fitStudyContext(messages, newest + 10));

  expect(text).not.toContain('AAAA');
  expect(text).not.toContain('BBBB');
  expect(text).toContain('b.ts');
});
