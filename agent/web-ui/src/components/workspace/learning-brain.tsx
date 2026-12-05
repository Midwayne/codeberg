import { useId, type CSSProperties } from 'react';

import { BrainLighting, CEREBELLUM, CEREBRUM, FOLIA, STEM, SULCI } from './learning-brain-shape';

/* The brain is about four-fifths as wide as it is long: slices half a pixel apart in depth. */
const SLICE_COUNT = 23;
const HALF_DEPTH = 5.5;

/* The cerebellum and brainstem sit near the middle, so only the inner slices draw them. */
const CEREBELLUM_DEPTH = 3.5;
const STEM_DEPTH = 1.2;

/* Slices draw at four times their size and scale down, so they stay sharp while they turn. */
const SLICE_PIXELS = 96;

/*
 * Each slice is the side outline at one depth. Slices shrink toward the front
 * and back so the stack rounds off like a solid, and nearer slices are lighter
 * so the rim reads as shadow.
 */
const SLICES = Array.from({ length: SLICE_COUNT }, (_, index) => {
  const depth = -HALF_DEPTH + (index * 2 * HALF_DEPTH) / (SLICE_COUNT - 1);
  const roundness = Math.sqrt(1 - (depth / (HALF_DEPTH + 1)) ** 2);

  return {
    depth: round(depth),
    scale: round(0.84 + 0.16 * roundness),
    ...tone((depth + HALF_DEPTH) / (2 * HALF_DEPTH)),
  };
});

/** A shaded brain built from depth slices, so it looks solid when it turns. */
export function LearningBrain() {
  const lighting = `learning-light-${useId().replace(/:/g, '')}`;

  return (
    <span className="learning-brain">
      <BrainLighting id={lighting} />
      {SLICES.map(({ depth, scale, light, dark }) => (
        <svg
          key={depth}
          className="learning-brain-slice"
          viewBox="0 0 48 48"
          width={SLICE_PIXELS}
          height={SLICE_PIXELS}
          style={{ '--depth': `${depth}px`, '--scale': scale, '--light': light, '--dark': dark } as CSSProperties}
        >
          <g filter={`url(#${lighting})`}>
            {Math.abs(depth) <= STEM_DEPTH && <path className="learning-brain-stem" d={STEM} />}
            {Math.abs(depth) <= CEREBELLUM_DEPTH && <Cerebellum />}
            <path className="learning-brain-mass" d={CEREBRUM} />
            {SULCI.map((sulcus) => <path key={sulcus} className="learning-brain-fold" d={sulcus} />)}
          </g>
        </svg>
      ))}
    </span>
  );
}

function Cerebellum() {
  return (
    <>
      <path className="learning-brain-mass learning-brain-cerebellum" d={CEREBELLUM} />
      {FOLIA.map((folium) => <path key={folium} className="learning-brain-fold learning-brain-folium" d={folium} />)}
    </>
  );
}

/* Nearer slices (toward 1) mix in white; farther ones (toward 0) mix in black. */
function tone(nearness: number): { light: string; dark: string } {
  return { light: `${Math.round(55 * nearness)}%`, dark: `${Math.round(30 * (1 - nearness))}%` };
}

function round(value: number): number {
  return Math.round(value * 100) / 100;
}
