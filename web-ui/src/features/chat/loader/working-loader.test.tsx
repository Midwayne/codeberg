import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';

import { loaderScenes } from './loader-scenes';
import { loaderForTurn, loaderVariants, WorkingLoader } from './working-loader';

describe('working loader', () => {
  it('starts with the morph and cycles through every variant on later turns', () => {
    expect(loaderForTurn(0)).toBe('morph');
    expect(loaderForTurn(1)).toBe('morph');

    const turns = loaderVariants.map((_, index) => loaderForTurn(index + 1));

    expect(turns).toEqual([...loaderVariants]);
    expect(loaderForTurn(loaderVariants.length + 1)).toBe('morph');
  });

  it('rotates through every scene that has a shader', () => {
    expect([...loaderVariants].sort()).toEqual(Object.keys(loaderScenes).sort());
  });

  it('renders a hidden canvas tagged with its variant', () => {
    const html = renderToStaticMarkup(<WorkingLoader variant="gyro" />);

    expect(html).toContain('aria-hidden="true"');
    expect(html).toContain('data-loader="gyro"');
    expect(html).toContain('<canvas class="working-loader-canvas"');
  });
});
