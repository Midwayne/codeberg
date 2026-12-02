import { expect, it } from 'vitest';

import { downloadName } from './portable-memory';

it('keeps the dated file name the server sends', () => {
  expect(downloadName('attachment; filename="codeberg-memory-2026-12-02.md"', 'markdown')).toBe(
    'codeberg-memory-2026-12-02.md',
  );
  expect(downloadName(null, 'json')).toBe('codeberg-memory.json');
});
