/** Which edge of the panel carries its resize handle. */
type Edge = 'start' | 'end';

type PanelBounds = { key: string; initial: number; min: number; max: number; edge: Edge };

/** Widths in pixels. The defaults match the fixed widths the panels had before they could be resized. */
export const PANELS = {
  sidebar: { key: 'codeberg.width.sidebar', initial: 256, min: 200, max: 480, edge: 'end' },
  activity: { key: 'codeberg.width.activity', initial: 416, min: 320, max: 800, edge: 'start' },
  source: { key: 'codeberg.width.source', initial: 640, min: 360, max: 1100, edge: 'start' },
} as const satisfies Record<string, PanelBounds>;

export type PanelName = keyof typeof PANELS;

const KEY_STEP = 16;
const KEY_STEP_LARGE = 64;

/* Widths set on this page, used when browser storage cannot keep them. */
const pageWidths = new Map<PanelName, number>();

function clamp(panel: PanelName, width: number): number {
  const { min, max } = PANELS[panel];

  return Math.round(Math.min(max, Math.max(min, width)));
}

/** The saved width for this browser, or the panel's default. */
export function loadPanelWidth(panel: PanelName): number {
  const fallback = pageWidths.get(panel) ?? PANELS[panel].initial;

  try {
    const stored = Number.parseInt(localStorage.getItem(PANELS[panel].key) ?? '', 10);

    return Number.isFinite(stored) ? clamp(panel, stored) : fallback;
  } catch {
    return fallback;
  }
}

export function savePanelWidth(panel: PanelName, width: number): void {
  const next = clamp(panel, width);
  pageWidths.set(panel, next);

  try {
    localStorage.setItem(PANELS[panel].key, String(next));
  } catch {
    /* pageWidths keeps the width for this page when browser storage is unavailable. */
  }
}

/** The width after the pointer moved from `startX` to `x`; a handle on the start edge grows leftward. */
export function dragWidth(panel: PanelName, startWidth: number, startX: number, x: number): number {
  const delta = PANELS[panel].edge === 'end' ? x - startX : startX - x;

  return clamp(panel, startWidth + delta);
}

/** The width after a key press on the handle, or undefined for a key it does not handle. */
export function keyWidth(panel: PanelName, width: number, key: string, large: boolean): number | undefined {
  const { min, max, edge } = PANELS[panel];
  const step = large ? KEY_STEP_LARGE : KEY_STEP;
  const outward = edge === 'end' ? 'ArrowRight' : 'ArrowLeft';
  const inward = edge === 'end' ? 'ArrowLeft' : 'ArrowRight';

  switch (key) {
    case outward:
      return clamp(panel, width + step);
    case inward:
      return clamp(panel, width - step);
    case 'Home':
      return min;
    case 'End':
      return max;
    default:
      return undefined;
  }
}
