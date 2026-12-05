import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';

import { LearningIndicator } from './learning-indicator';

it('shows only a brain, keeping the description for hover and screen readers', () => {
  const html = renderToStaticMarkup(<LearningIndicator />);
  const visible = html.replace(/<span class="sr-only">.*?<\/span>/, '').replace(/<[^>]+>/g, '');

  expect(html).toContain('role="status"');
  expect(html).toContain('title="Updating knowledge and learning data"');
  expect(html).toContain('learning-brain');
  expect(visible).toBe('');
});
