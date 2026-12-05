import type { CSSProperties } from 'react';

/* A side-view brain in a 48-unit box, centred near (25, 23). */
const CEREBRUM =
  'M14 25 C11 23 11.5 17.5 15.5 16 C16.5 13 20.5 11.8 23.5 13 C26 11.4 30 11.6 32 13.8 C35.5 13.8 38 16.8 37.2 20 '
  + 'C39 22.4 37.8 26 35 26.6 C33.5 28.6 30.6 28.6 29.4 27.4 C27.4 29.6 23.6 29.8 21.6 28 C19 30 15.4 28.8 14 25 Z';

const CEREBELLUM = 'M29.4 27.4 C30.2 30.8 34.6 31.2 35.6 26.6 C33.8 28.4 31.4 28.6 29.4 27.4 Z';

const STEM = 'M28.6 29.4 C28.8 31.8 28 33.4 26.8 34.4';

const FOLDS = [
  'M16 24 C19 22.2 23 23.6 26 22.6 C28 22 29.6 23.6 29.2 25.6',
  'M18.4 18.6 C20.4 17.4 22.4 19.4 24.6 18.2',
  'M26 14.6 C25.8 16.8 28.2 17.8 29.6 16.4',
  'M32 17.6 C34 18 34.8 20.4 33.6 22.4',
  'M20.4 25.8 C21.8 27 24 27 25.2 26',
];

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
    scale: round(0.72 + 0.28 * roundness),
    ...tone((depth + HALF_DEPTH) / (2 * HALF_DEPTH)),
  };
});

/** A shaded brain built from depth slices, so it looks solid when it turns. */
export function LearningBrain() {
  return (
    <span className="learning-brain">
      {SLICES.map(({ depth, scale, light, dark }) => (
        <svg
          key={depth}
          className="learning-brain-slice"
          viewBox="0 0 48 48"
          width={SLICE_PIXELS}
          height={SLICE_PIXELS}
          style={{ '--depth': `${depth}px`, '--scale': scale, '--light': light, '--dark': dark } as CSSProperties}
        >
          <path className="learning-brain-mass" d={CEREBRUM} />
          {Math.abs(depth) <= CEREBELLUM_DEPTH && <path className="learning-brain-mass learning-brain-cerebellum" d={CEREBELLUM} />}
          {Math.abs(depth) <= STEM_DEPTH && <path className="learning-brain-stem" d={STEM} />}
          {FOLDS.map((fold) => <path key={fold} className="learning-brain-fold" d={fold} />)}
        </svg>
      ))}
    </span>
  );
}

/* Nearer slices (toward 1) mix in white; farther ones (toward 0) mix in black. */
function tone(nearness: number): { light: string; dark: string } {
  return { light: `${Math.round(55 * nearness)}%`, dark: `${Math.round(30 * (1 - nearness))}%` };
}

function round(value: number): number {
  return Math.round(value * 100) / 100;
}
