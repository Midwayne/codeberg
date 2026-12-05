export type RGB = [number, number, number];

/* At rest the brain is turned a little toward the viewer, so its depth shows. */
export const REST_YAW = -0.45;

/* Matches the 4.2 s cycle in learning-indicator.css: the spin runs from 57% to 92%. */
const CYCLE_MS = 4200;
const SPIN_START = 0.57;
const SPIN_END = 0.92;

/** The brain's turn, in radians, at a moment of the indicator's cycle. */
export function yawAt(cycleMs: number): number {
  const phase = (((cycleMs % CYCLE_MS) + CYCLE_MS) % CYCLE_MS) / CYCLE_MS;
  const progress = Math.min(1, Math.max(0, (phase - SPIN_START) / (SPIN_END - SPIN_START)));

  // Ease in and out, like the CSS cycle it replaces.
  const eased = 0.5 - 0.5 * Math.cos(Math.PI * progress);

  return REST_YAW + 2 * Math.PI * eased;
}

/**
 * Reads the time of the rods' CSS cycle so the spin stays in step with them.
 * With reduced motion there is no cycle and the brain stays at rest.
 */
export function cycleTime(art: Element | null): number | null {
  const animations = art?.getAnimations?.() ?? [];
  const cycle = animations.find((animation) => (animation as CSSAnimation).animationName === 'learning-light');
  const time = cycle?.currentTime;

  return typeof time === 'number' ? time : null;
}

/** Resolves an element's text color to sRGB channels from 0 to 1, whatever color syntax the theme uses. */
export function readColor(element: Element, probe: CanvasRenderingContext2D): RGB {
  probe.clearRect(0, 0, 1, 1);
  probe.fillStyle = getComputedStyle(element).color;
  probe.fillRect(0, 0, 1, 1);

  const [red = 0, green = 0, blue = 0] = probe.getImageData(0, 0, 1, 1).data;
  return [red / 255, green / 255, blue / 255];
}
