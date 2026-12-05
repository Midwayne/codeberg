import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';

import { FlatBrain, grooveDepth, SULCI } from './learning-brain-shape';

it('places each groove of the flat brain between its front and back', () => {
  const front = 'M12 20 C13 20 14 21 15 21';
  const back = 'M36 20 C37 20 38 21 38 22';

  expect(grooveDepth(front)).toBeLessThan(0.2);
  expect(grooveDepth(back)).toBeGreaterThan(0.85);

  for (const sulcus of SULCI) {
    expect(grooveDepth(sulcus)).toBeGreaterThanOrEqual(0);
    expect(grooveDepth(sulcus)).toBeLessThanOrEqual(1);
  }
});

it('gives every groove of the flat brain a glow line that knows where it sits', () => {
  const html = renderToStaticMarkup(<FlatBrain />);
  const glows = [...html.matchAll(/class="learning-brain-glow"[^>]*--at:([\d.]+)/g)];

  expect(glows).toHaveLength(SULCI.length);
});
