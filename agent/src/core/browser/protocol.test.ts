import { expect, it } from 'vitest';

import { parseWorkerResult } from './protocol.js';

const line = (extra: object) => JSON.stringify({ status: 'completed', result: 'done', keepOpen: false, ...extra });

it('keeps the token usage a worker reports and rejects counts that are not whole, non-negative numbers', () => {
  const usage = { inputTokens: 1200, outputTokens: 300, cacheReadTokens: 200, cacheWriteTokens: 0 };

  expect(parseWorkerResult(line({ usage })).usage).toEqual(usage);
  expect(parseWorkerResult(line({})).usage).toBeUndefined();

  expect(() => parseWorkerResult(line({ usage: { ...usage, outputTokens: -1 } }))).toThrow('Invalid');
  expect(() => parseWorkerResult(line({ usage: { ...usage, inputTokens: 1.5 } }))).toThrow('Invalid');
  expect(() => parseWorkerResult(line({ usage: 'lots' }))).toThrow('Invalid');
});
