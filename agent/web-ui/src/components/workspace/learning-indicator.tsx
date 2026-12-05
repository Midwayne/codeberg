import { useId, type CSSProperties } from 'react';

import './learning-indicator.css';

const DESCRIPTION = 'Updating knowledge and learning data';

/* A side-view brain: outline, folds, cerebellum, and brainstem, in a 48-unit box. */
const BRAIN_PATHS = [
  'M14 25 C11 23 11.5 17.5 15.5 16 C16.5 13 20.5 11.8 23.5 13 C26 11.4 30 11.6 32 13.8 C35.5 13.8 38 16.8 37.2 20 '
    + 'C39 22.4 37.8 26 35 26.6 C33.5 28.6 30.6 28.6 29.4 27.4 C27.4 29.6 23.6 29.8 21.6 28 C19 30 15.4 28.8 14 25 Z',
  'M16 24 C19 22.2 23 23.6 26 22.6 C28 22 29.6 23.6 29.2 25.6',
  'M18.4 18.6 C20.4 17.4 22.4 19.4 24.6 18.2',
  'M26 14.6 C25.8 16.8 28.2 17.8 29.6 16.4',
  'M32 17.6 C34 18 34.8 20.4 33.6 22.4',
  'M20.4 25.8 C21.8 27 24 27 25.2 26',
  'M30 27.8 C30.8 30.6 34.2 30.8 35.2 27.2',
  'M28.6 29.4 C28.8 31.8 28 33.4 26.8 34.4',
];

const CENTER = { x: 25, y: 23 };
const RAY_COUNT = 10;

/* Short rays all around the brain, clockwise from the top. */
const RAYS = Array.from({ length: RAY_COUNT }, (_, index) => {
  const angle = ((index * 360) / RAY_COUNT - 90) * (Math.PI / 180);

  const point = (radius: number) => ({
    x: round(CENTER.x + radius * Math.cos(angle)),
    y: round(CENTER.y + radius * Math.sin(angle)),
  });

  return { from: point(18), to: point(22) };
});

/**
 * While background learning runs, the header shows a small brain whose rays
 * light up one at a time, instead of words. Hovering names the work, and
 * screen readers hear it.
 */
export function LearningIndicator() {
  return (
    <span role="status" title={DESCRIPTION} className="learning-indicator flex shrink-0 items-center px-1">
      <span className="sr-only">{DESCRIPTION}…</span>
      <GlowingBrain />
    </span>
  );
}

function GlowingBrain() {
  const glow = `learning-glow-${useId().replace(/:/g, '')}`;

  return (
    <svg aria-hidden="true" className="learning-brain" viewBox="0 0 48 48" width={24} height={24} fill="none"
      stroke="currentColor" strokeWidth={2.2} strokeLinecap="round" strokeLinejoin="round">
      <defs>
        <filter id={glow} x="-100%" y="-100%" width="300%" height="300%">
          <feGaussianBlur stdDeviation="1.6" />
        </filter>
      </defs>

      <g className="learning-brain-body">
        {BRAIN_PATHS.map((path) => <path key={path} d={path} />)}
      </g>

      {RAYS.map(({ from, to }, index) => (
        <g key={index} className="learning-ray" style={{ '--ray': index } as CSSProperties}>
          <line className="learning-ray-halo" x1={from.x} y1={from.y} x2={to.x} y2={to.y} filter={`url(#${glow})`} />
          <line className="learning-ray-line" x1={from.x} y1={from.y} x2={to.x} y2={to.y} />
        </g>
      ))}
    </svg>
  );
}

function round(value: number): number {
  return Math.round(value * 10) / 10;
}
