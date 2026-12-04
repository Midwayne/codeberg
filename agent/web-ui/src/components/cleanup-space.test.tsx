import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';

import { CleanupSpace } from './cleanup-space';

it('counts only the selected categories as space to free', () => {
  const rows = [
    { category: 'chats' as const, count: 3, bytes: 1024 },
    { category: 'knowledge' as const, count: 1, bytes: 4096 },
  ];
  const html = renderToStaticMarkup(<CleanupSpace rows={rows} selected={['knowledge']} />);

  expect(html).toContain('to free · 1 file<');
  expect(html).toMatch(/data-category="chats" data-selected="false"/);
  expect(html).toMatch(/data-category="knowledge" data-selected="true"/);
});

it('says the space is still being calculated, or unavailable, instead of showing zero', () => {
  const loading = renderToStaticMarkup(<CleanupSpace rows={undefined} selected={['chats']} />);
  const failed = renderToStaticMarkup(<CleanupSpace rows={undefined} unavailable selected={['chats']} />);

  expect(loading).toContain('Calculating…');
  expect(loading).not.toContain('to free');
  expect(failed).toContain('Unavailable');
});
