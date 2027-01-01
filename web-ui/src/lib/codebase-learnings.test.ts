import { expect, it } from 'vitest';

import { codebaseStatusText, type CodebaseLearningsStatus } from './codebase-learnings';

const base: CodebaseLearningsStatus = { status: 'idle', updated_at: '', available: true, active: true };

it('says what the study holds: unavailable, running, never run, or failed with earlier notes kept', () => {
  expect(codebaseStatusText({ ...base, available: false })).toContain('learning model');
  expect(codebaseStatusText({ ...base, status: 'studying' })).toContain('Studying');
  expect(codebaseStatusText(base)).toBe('Not studied yet');

  const failed = codebaseStatusText({ ...base, status: 'failed', error: 'timeout', notes: 'n', files: ['a', 'b'], output_tokens: 12,
    studied_at: '2026-12-01T00:00:00.000Z' });
  expect(failed).toMatch(/^Last studied .* · 2 files read · 12 tokens · Last study failed: timeout$/);
});
