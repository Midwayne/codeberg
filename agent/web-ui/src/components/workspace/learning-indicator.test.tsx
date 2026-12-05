import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';

import { LearningIndicator } from './learning-indicator';

it('shows only a brain, keeping the description for hover and screen readers', () => {
  const html = renderToStaticMarkup(<LearningIndicator />);
  const visible = html.replace(/<span class="sr-only">.*?<\/span>/, '').replace(/<[^>]+>/g, '');

  expect(html).toContain('role="status"');
  const title = html.match(/title="([^"]+)"/)?.[1];
  const spoken = html.match(/<span class="sr-only">(.*?)…<\/span>/)?.[1];

  expect(title).toBeTruthy();
  expect(spoken).toBe(title);
  expect(html).toContain('learning-brain');
  expect(visible).toBe('');
});

it('numbers the rods left to right so they light in turn over the brain', () => {
  const html = renderToStaticMarkup(<LearningIndicator />);
  const order = [...html.matchAll(/--ray:(\d+)/g)].map((match) => Number(match[1]));

  expect(order).toEqual([0, 1, 2, 3]);
});
