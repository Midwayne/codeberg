import { record } from '@/shared/utils/normalize-values';
import { ensureContrast, hexColor, opaque, readableOn } from '@/features/themes/color';
import type { LoaderStyle, Palette } from '@/features/themes/theme-types';

/* The loader is a graphic, not text, so it needs the 3:1 contrast WCAG asks of UI shapes. */
const GRAPHIC_CONTRAST = 3;

/**
 * Keeps the loader colors a theme suggests, made opaque and nudged toward the
 * text color until they stand out from the page. Colors left out follow the
 * palette, so this returns undefined when the theme sets neither.
 */
export function normalizeLoader(value: unknown, palette: Palette): LoaderStyle | undefined {
  const raw = record(value);
  if (!raw) return undefined;

  const visible = (color: string | undefined) =>
    color && ensureContrast(opaque(color), [palette.background], GRAPHIC_CONTRAST, readableOn(palette.background));

  const color = visible(hexColor(raw.color));
  const accent = visible(hexColor(raw.accent));

  const loader: LoaderStyle = {
    ...(color ? { color } : {}),
    ...(accent ? { accent } : {}),
  };

  return Object.keys(loader).length > 0 ? loader : undefined;
}
