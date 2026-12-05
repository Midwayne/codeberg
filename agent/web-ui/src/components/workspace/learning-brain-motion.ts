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
 * Reads the time of the glow's CSS cycle so the spin stays in step with it.
 * With reduced motion there is no cycle and the brain stays at rest.
 */
export function cycleTime(art: Element | null): number | null {
  const animations = art?.getAnimations?.() ?? [];
  const cycle = animations.find((animation) => (animation as CSSAnimation).animationName === 'learning-light');
  const time = cycle?.currentTime;

  return typeof time === 'number' ? time : null;
}

/** How far the CSS cycle has swept light through the grooves, 0 to 1. */
export function sweepAt(art: Element | null): number {
  return sweepFrom(art ? getComputedStyle(art).getPropertyValue('--learning-lit') : '');
}

/**
 * Parses the sweep, clamped to 0 to 1. Without a readable value (no cycle, or
 * no registered property) every groove is lit.
 */
export function sweepFrom(value: string): number {
  const sweep = Number.parseFloat(value);

  return Number.isFinite(sweep) ? Math.min(1, Math.max(0, sweep)) : 1;
}
