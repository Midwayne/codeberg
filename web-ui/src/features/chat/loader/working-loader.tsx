import { useEffect, useRef, useState } from 'react';

import { readColor } from '@/features/themes/css-color';
import { useReducedMotion } from '@/features/themes/scene/use-scene-frame';
import { drawLoader, type LoaderColors } from './loader-renderer';
import type { LoaderVariant } from './loader-scenes';

import './working-loader.css';
import './working-loader-motion.css';

export type { LoaderVariant };

export const loaderVariants = ['morph', 'twist', 'blob', 'gyro', 'burst', 'stack'] as const satisfies readonly LoaderVariant[];

/* The first turn shows the morph; later turns cycle so the loader stays fresh within one chat. */
export function loaderForTurn(turn: number): LoaderVariant {
  return loaderVariants[Math.max(0, turn - 1) % loaderVariants.length]!;
}

/* CSS size of the loader, in pixels. */
const SIZE = 24;

/* Theme changes are rare, so the color is re-read only this often (in frames). */
const COLOR_EVERY = 30;

type WorkingLoaderProps = { variant: LoaderVariant };

/**
 * A small decorative solid rendered in WebGL; the surrounding status region
 * carries the accessible text. Without WebGL it falls back to a CSS cube.
 */
export function WorkingLoader({ variant }: WorkingLoaderProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [flat, setFlat] = useState(false);
  const still = useReducedMotion();

  useEffect(() => {
    if (!canvas.current) return;

    return animateLoader(canvas.current, variant, still, () => setFlat(true));
  }, [variant, still]);

  return (
    <span aria-hidden="true" className="working-loader" data-loader={variant}>
      {flat ? <FallbackCube /> : <canvas ref={canvas} className="working-loader-canvas" />}
    </span>
  );
}

/** Draws the loader whenever its moment or color changes; returns a cleanup. */
function animateLoader(canvas: HTMLCanvasElement, variant: LoaderVariant, still: boolean, onFail: () => void): (() => void) | undefined {
  // Twice the screen's pixels, scaled down, so thin edges don't sparkle as it moves.
  const scale = 2 * Math.max(1, Math.round(window.devicePixelRatio || 1));
  canvas.width = SIZE * scale;
  canvas.height = SIZE * scale;

  const target = canvas.getContext('2d');
  const probe = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  if (!target || !probe) {
    onFail();
    return undefined;
  }

  // Each loader keeps its own clock, so it always starts from rest.
  const start = performance.now();
  let frame = 0;
  let request = 0;
  let colors = readColors(canvas, probe);
  let drawn = '';

  const tick = () => {
    if (frame++ % COLOR_EVERY === 0) colors = readColors(canvas, probe);

    // Reduced motion holds the opening pose and redraws only for a new theme color.
    const seconds = still ? 0 : (performance.now() - start) / 1000;
    const key = `${seconds} ${colors.base.join(' ')} ${colors.accent.join(' ')}`;

    if (key !== drawn && !drawLoader(target, variant, seconds, colors)) return onFail();

    drawn = key;
    request = requestAnimationFrame(tick);
  };

  tick();

  return () => cancelAnimationFrame(request);
}

/* The canvas carries the theme's loader colors: its text color is the body, its outline color the accent. */
function readColors(canvas: HTMLCanvasElement, probe: CanvasRenderingContext2D): LoaderColors {
  return { base: readColor(canvas, probe), accent: readColor(canvas, probe, 'outline-color') };
}

const faces = ['front', 'back', 'right', 'left', 'top', 'bottom'] as const;

/* A CSS cube that tumbles in place, for browsers without WebGL. */
function FallbackCube() {
  return (
    <span className="loader-view">
      <span className="loader-box">
        {faces.map((face) => (
          <span key={face} className="loader-face" data-face={face} />
        ))}
      </span>
    </span>
  );
}
