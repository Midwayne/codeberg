import type { CodeFont, ThemeFont } from './theme-types';

/* System font stacks only: themes never download fonts, so they work offline. */
export const FONT_STACKS: Record<ThemeFont, string> = {
  sans: 'ui-sans-serif, system-ui, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"',
  serif: 'ui-serif, "Iowan Old Style", "Palatino Linotype", Georgia, Cambria, serif',
  mono: 'ui-monospace, "JetBrains Mono", "SF Mono", Menlo, Consolas, monospace',
  rounded: 'ui-rounded, "SF Pro Rounded", "Arial Rounded MT", Nunito, Quicksand, ui-sans-serif, system-ui, sans-serif',
  slab: 'Rockwell, "Roboto Slab", "Zilla Slab", "Bitstream Charter", "Courier New", Georgia, serif',
};

export const CODE_STACKS: Record<CodeFont, string> = {
  mono: FONT_STACKS.mono,
  typewriter: '"Courier Prime", "American Typewriter", "Courier New", Courier, ui-monospace, monospace',
  narrow: 'Iosevka, "Iosevka Term", "PragmataPro", "Roboto Mono", "Ubuntu Mono", ui-monospace, monospace',
};

/* Letter spacing per face: sans faces read better slightly tightened at UI
   sizes, serifs barely, and monospaced or slab faces keep their own fit. */
const TRACKING: Record<ThemeFont, { body: string; heading: string }> = {
  sans: { body: '-0.01em', heading: '-0.02em' },
  rounded: { body: '-0.01em', heading: '-0.02em' },
  serif: { body: '0em', heading: '-0.005em' },
  mono: { body: 'normal', heading: 'normal' },
  slab: { body: 'normal', heading: 'normal' },
};

/** Letter spacing for body text and headings in the given faces. */
export function fontTracking(body: ThemeFont, heading: ThemeFont) {
  return { body: TRACKING[body].body, heading: TRACKING[heading].heading };
}
