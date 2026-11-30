import { expect, it } from 'vitest';

import { stateForRequest } from './use-cited-source';

const source = { repo: 'core', path: 'a.c', content: 'x', startLine: 1, totalLines: 1 };

it('treats a result for another citation as still loading, so the old file never shows under the new header', () => {
  const stored = { request: 'a.c:1', state: { status: 'ready' as const, source } };

  expect(stateForRequest(stored, 'b.c:500')).toEqual({ status: 'loading' });
  expect(stateForRequest(stored, 'a.c:1')).toEqual({ status: 'ready', source });
});
