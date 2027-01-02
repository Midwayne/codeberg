import { expect, it } from 'vitest';

import { datasetFileName } from './training-export-api';

it('keeps the dated file name the server sends', () => {
  expect(datasetFileName('attachment; filename="codeberg-eval-2026-12-02.jsonl"', 'eval')).toBe(
    'codeberg-eval-2026-12-02.jsonl',
  );
  expect(datasetFileName(null, 'eval')).toBe('codeberg-eval.jsonl');
});
