import { useId, type CSSProperties } from 'react';

import { LearningBrain } from './learning-brain';
import './learning-indicator.css';

const DESCRIPTION = 'Updating knowledge and learning data';

const CENTER = { x: 25, y: 23 };
const RAY_COUNT = 10;

/* Half the rod's thickness, in the 48-unit box, for its cross-wise shading. */
const ROD_RADIUS = 1.4;

/* Short rods all around the brain, clockwise from the top. */
const RAYS = Array.from({ length: RAY_COUNT }, (_, index) => {
  const angle = ((index * 360) / RAY_COUNT - 90) * (Math.PI / 180);

  const point = (radius: number, sideways = 0) => ({
    x: round(CENTER.x + radius * Math.cos(angle) - sideways * Math.sin(angle)),
    y: round(CENTER.y + radius * Math.sin(angle) + sideways * Math.cos(angle)),
  });

  // The shading runs across the rod, from one side of its middle to the other.
  return { from: point(18), to: point(22), side: point(20, -ROD_RADIUS), otherSide: point(20, ROD_RADIUS) };
});

/**
 * While background learning runs, the header shows a small 3D brain instead
 * of words. Its rods light up in turn and stay lit; after a full circle they
 * go dark, the brain spins once, and the cycle starts again. Hovering names
 * the work, and screen readers hear it.
 */
export function LearningIndicator() {
  return (
    <span role="status" title={DESCRIPTION} className="learning-indicator flex shrink-0 items-center px-1">
      <span className="sr-only">{DESCRIPTION}…</span>
      <span aria-hidden="true" className="learning-art">
        <LearningBrain />
        <LearningRays />
      </span>
    </span>
  );
}

function LearningRays() {
  const id = useId().replace(/:/g, '');

  return (
    <svg className="learning-rays" viewBox="0 0 48 48" width={24} height={24} fill="none" strokeLinecap="round">
      <defs>
        <filter id={`${id}-glow`} filterUnits="userSpaceOnUse" x="-6" y="-6" width="60" height="60">
          <feGaussianBlur stdDeviation="1.6" />
        </filter>
        {RAYS.map(({ side, otherSide }, index) => (
          <linearGradient key={index} id={`${id}-rod-${index}`} gradientUnits="userSpaceOnUse"
            x1={side.x} y1={side.y} x2={otherSide.x} y2={otherSide.y}>
            <stop offset="0" className="learning-rod-edge" />
            <stop offset="0.35" className="learning-rod-shine" />
            <stop offset="1" className="learning-rod-shadow" />
          </linearGradient>
        ))}
      </defs>

      {RAYS.map(({ from, to }, index) => (
        <g key={index} className="learning-ray" style={{ '--ray': index } as CSSProperties}>
          <line className="learning-ray-halo" x1={from.x} y1={from.y} x2={to.x} y2={to.y} filter={`url(#${id}-glow)`} />
          <line className="learning-ray-rod" x1={from.x} y1={from.y} x2={to.x} y2={to.y} stroke={`url(#${id}-rod-${index})`} />
        </g>
      ))}
    </svg>
  );
}

function round(value: number): number {
  return Math.round(value * 10) / 10;
}
