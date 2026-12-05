import { useId, type CSSProperties } from 'react';

/*
 * The fallback where WebGL is unavailable: a side-view brain facing left, in a 48-unit box centred near (25, 23):
 * frontal lobe on the left, temporal lobe bulging below, occipital lobe at
 * the back, with the cerebellum and brainstem tucked underneath.
 */
export const CEREBRUM =
  'M12.5 24 C10.5 20.5 11.5 15.5 15.5 13.2 C18.5 11 23 10.6 27 11.2 C31.5 11.8 35.5 14 37.4 17.6 '
  + 'C38.8 20.2 38.6 23.4 36.8 25.4 C35.6 26.8 33.4 27.2 31.6 26.8 C29.8 28.6 27 29.6 24 29.4 '
  + 'C20.6 29.2 18.2 28 17.4 26.4 C16.8 25.6 15.4 25.6 14.4 26 C13.4 26.2 12.8 25.4 12.5 24 Z';

export const CEREBELLUM =
  'M30.5 27 C30.8 30.4 34.6 31.6 36.8 29 C37.6 27.6 37.2 26 36.6 25.6 C35 27 32.6 27.4 30.5 27 Z';

export const STEM = 'M28.6 28.6 C29 31.2 28.6 33.4 27.6 35.4';

/* Grooves between the folds: the lateral and central grooves first, then smaller ones. */
export const SULCI = [
  'M17.6 25.6 C21 23.6 25 23.4 29.6 22.4 C31.2 22 32 21 32.4 19.8',
  'M27.6 11.4 C26.4 14.4 27.8 16.2 26.4 18.6 C25.6 20 26.2 21.4 25.4 23',
  'M15 17 C17 16.4 18.4 17.8 20.6 16.8 C22 16.2 22.8 14.8 22.4 12.6',
  'M13.6 21.4 C15.6 20.4 17.6 21.6 19.6 20.4 C21 19.6 22.4 20.2 23 21.6',
  'M30.4 12.6 C29.6 15.4 31.6 16.4 32.6 18.2',
  'M34.2 15.2 C33.6 17.4 35.4 18.6 36.4 20.6',
  'M28.6 18.8 C30 19.6 29.4 21 30.8 21.4',
  'M19.6 27.6 C22.4 26.4 25.6 27 28.4 25.6 C29.6 25 30.6 25.4 31.4 26',
  'M33.4 23.8 C34.6 22.4 36 23.4 37.4 22.2',
];

/* The cerebellum's fine parallel ridges. */
export const FOLIA = [
  'M31.4 28.4 C33 29.2 35 29 36.6 27.6',
  'M32 29.9 C33.4 30.6 35.2 30.2 36.2 29.2',
];

/*
 * Lights the brain from the upper left. The drawing's brightness becomes a
 * height map, so the darker grooves sink and the folds between them rise;
 * diffuse light shades the slopes and a soft specular glint sits on the ridges.
 */
export function BrainLighting({ id }: { id: string }) {
  return (
    <svg className="learning-brain-defs" width={0} height={0} aria-hidden="true">
      <filter id={id} filterUnits="userSpaceOnUse" x="0" y="0" width="48" height="48" colorInterpolationFilters="sRGB">
        <feColorMatrix in="SourceGraphic" type="matrix" result="lum"
          values="0 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0.3 0.59 0.11 0 0" />
        <feGaussianBlur in="lum" stdDeviation="0.8" result="height" />

        <feDiffuseLighting in="height" surfaceScale="3" diffuseConstant="1.15" lightingColor="white" result="diffuse">
          <feDistantLight azimuth="225" elevation="58" />
        </feDiffuseLighting>
        <feSpecularLighting in="height" surfaceScale="3" specularConstant="0.3" specularExponent="12"
          lightingColor="white" result="glint">
          <feDistantLight azimuth="225" elevation="60" />
        </feSpecularLighting>

        <feComposite in="SourceGraphic" in2="diffuse" operator="arithmetic" k1="1" result="shaded" />
        <feComposite in="glint" in2="SourceAlpha" operator="in" result="ridges" />
        <feComposite in="shaded" in2="ridges" operator="arithmetic" k2="1" k3="1" result="lit" />
        <feComposite in="lit" in2="SourceAlpha" operator="in" />
      </filter>
    </svg>
  );
}

/* The cerebrum's front and back edges, in the 48-unit box. */
const FRONT = 11;
const BACK = 39;

/** Where a groove sits from front (0) to back (1): the mean of its x coordinates. */
export function grooveDepth(path: string): number {
  const xs = [...path.matchAll(/(-?[\d.]+) -?[\d.]+/g)].map((match) => Number(match[1]));
  const mean = xs.reduce((sum, x) => sum + x, 0) / xs.length;

  return Math.round(((mean - FRONT) / (BACK - FRONT)) * 100) / 100;
}

/** The side view alone, lit like a relief, for browsers without WebGL. */
export function FlatBrain() {
  const lighting = `learning-light-${useId().replace(/:/g, '')}`;

  return (
    <svg className="learning-brain-flat" viewBox="0 0 48 48">
      <BrainLighting id={lighting} />
      <g filter={`url(#${lighting})`}>
        <path className="learning-brain-stem" d={STEM} />
        <path className="learning-brain-mass learning-brain-cerebellum" d={CEREBELLUM} />
        {FOLIA.map((folium) => <path key={folium} className="learning-brain-fold learning-brain-folium" d={folium} />)}
        <path className="learning-brain-mass" d={CEREBRUM} />
        {SULCI.map((sulcus) => <path key={sulcus} className="learning-brain-fold" d={sulcus} />)}
      </g>

      {SULCI.map((sulcus) => (
        <path key={sulcus} className="learning-brain-glow" d={sulcus}
          style={{ '--at': grooveDepth(sulcus) } as CSSProperties} />
      ))}
    </svg>
  );
}
