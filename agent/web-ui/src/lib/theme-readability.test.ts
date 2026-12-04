import { describe, expect, it } from 'vitest';

import { contrast } from './color';
import { THEMES, type Palette } from './theme-palettes';

/* WCAG 2.2 criterion 1.4.3: text needs 4.5:1 on every surface it sits on. */
describe.each(THEMES)('$label', (theme) => {
  const palette: Palette = theme.palette;
  const surfaces = [palette.background, palette.surface, palette.raised];

  it('keeps body, secondary and link text at 4.5:1 on every surface', () => {
    const texts = [palette.foreground, palette.mutedForeground, palette.link ?? palette.primary];

    for (const text of texts) {
      for (const surface of surfaces) {
        expect(contrast(text, surface)).toBeGreaterThanOrEqual(4.5);
      }
    }
  });
});
