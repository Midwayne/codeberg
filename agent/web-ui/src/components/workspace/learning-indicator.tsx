import { useId, type CSSProperties } from 'react';

import { LearningBrain } from './learning-brain';
import './learning-indicator.css';

const DESCRIPTION = 'Learning your preferences';

const CENTER = { x: 25, y: 23 };
/*
 * Four rods fan out over the top of the brain, left to right. Evenly matched
 * rods look machine-made, so each has its own angle (degrees from straight
 * up, clockwise), distance from the centre, length, and thickness in the
 * 48-unit box. The values are fixed so the icon never jitters.
 */
const ROD_SHAPES = [
  { angle: -64, start: 18.2, length: 3.6, width: 2.5 },
  { angle: -21, start: 17.6, length: 4.8, width: 2.8 },
  { angle: 23, start: 17.8, length: 4.4, width: 2.7 },
  { angle: 66, start: 18.4, length: 3.2, width: 2.4 },
];

/* The glow is this much wider than its rod. */
const HALO_EXTRA = 2.2;

const RAYS = ROD_SHAPES.map(({ angle: degrees, start, length, width }) => {
  const angle = (degrees - 90) * (Math.PI / 180);

  const point = (radius: number, sideways = 0) => ({
    x: round(CENTER.x + radius * Math.cos(angle) - sideways * Math.sin(angle)),
    y: round(CENTER.y + radius * Math.sin(angle) + sideways * Math.cos(angle)),
  });

  // The shading runs across the rod, from one side of its middle to the other.
  const middle = start + length / 2;

  return {
    from: point(start),
    to: point(start + length),
    width,
    side: point(middle, -width / 2),
    otherSide: point(middle, width / 2),
  };
});

/**
 * While background learning runs, the header shows a small 3D brain instead
 * of words. Its rods light up in turn and stay lit; once all are lit they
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

      {RAYS.map(({ from, to, width }, index) => (
        <g key={index} className="learning-ray" style={{ '--ray': index } as CSSProperties}>
          <line className="learning-ray-halo" x1={from.x} y1={from.y} x2={to.x} y2={to.y} strokeWidth={width + HALO_EXTRA}
            filter={`url(#${id}-glow)`} />
          <line className="learning-ray-rod" x1={from.x} y1={from.y} x2={to.x} y2={to.y} strokeWidth={width}
            stroke={`url(#${id}-rod-${index})`} />
        </g>
      ))}
    </svg>
  );
}

function round(value: number): number {
  return Math.round(value * 10) / 10;
}
