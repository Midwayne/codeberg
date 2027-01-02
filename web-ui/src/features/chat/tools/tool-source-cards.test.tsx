import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';

import { HitList, HIT_PAGE } from './tool-source-cards';

// Grep hits: id 0 (identity falls back to path and line), no symbol, no score.
const hits = (count: number) => Array.from({ length: count }, (_, i) => ({
  id: 0,
  path: `src/file${i}.c`,
  symbol: '',
  start_line: i + 1,
  end_line: i + 1,
  score: 0,
  snippet: `line ${i}`,
}));

it('renders a large result a page at a time, with the rest behind a button', () => {
  const html = renderToStaticMarkup(<HitList icon={null} title="Grep" hits={hits(HIT_PAGE * 2 + 5)} />);

  expect(html.match(/class="source-card /g)).toHaveLength(HIT_PAGE);
  expect(html).toContain(`Show ${HIT_PAGE} more (${HIT_PAGE + 5} left)`);
});

it('shows a short result whole, without the button', () => {
  const html = renderToStaticMarkup(<HitList icon={null} title="Grep" hits={hits(3)} />);

  expect(html.match(/class="source-card /g)).toHaveLength(3);
  expect(html).not.toContain('Show');
});
