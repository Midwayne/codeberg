import { useEffect, useRef, useState } from 'react';

import { readColor } from '@/features/themes/css-color';
import { cycleTime, REST_YAW, sweepAt, yawAt } from './learning-brain-motion';
import { createBrainRenderer } from './learning-brain-renderer';
import { FlatBrain } from './learning-brain-shape';

/* Matches --learning-size in learning-indicator.css, in CSS pixels. */
const SIZE = 28;

/* Theme changes are rare, so the color is re-read only this often (in frames). */
const COLOR_EVERY = 30;

/**
 * A solid brain rendered in WebGL, so it keeps its shape from every side as
 * it turns. Without WebGL it falls back to a flat side view.
 */
export function LearningBrain() {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [flat, setFlat] = useState(false);

  useEffect(() => {
    if (!canvas.current) return;

    return animateBrain(canvas.current, () => setFlat(true));
  }, []);

  return (
    <span className="learning-brain">
      {flat ? <FlatBrain /> : <canvas ref={canvas} className="learning-brain-canvas" />}
    </span>
  );
}

/** Draws the brain whenever its turn or color changes; returns a cleanup. */
function animateBrain(canvas: HTMLCanvasElement, onFail: () => void): (() => void) | undefined {
  // Twice the screen's pixels, scaled down, so fine grooves don't sparkle as it turns.
  const scale = 2 * Math.max(1, Math.round(window.devicePixelRatio || 1));
  canvas.width = SIZE * scale;
  canvas.height = SIZE * scale;

  const renderer = createBrainRenderer(canvas);
  const probe = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  if (!renderer || !probe) {
    onFail();
    return undefined;
  }

  const art = canvas.closest('.learning-art');
  let frame = 0;
  let request = 0;
  let colors = readColors(canvas, probe);
  let drawn = '';

  const tick = () => {
    if (frame++ % COLOR_EVERY === 0) colors = readColors(canvas, probe);

    const time = cycleTime(art);
    const yaw = time === null ? REST_YAW : yawAt(time);
    const lit = sweepAt(art);
    const key = `${yaw.toFixed(4)} ${lit.toFixed(3)} ${colors.base.join(' ')} ${colors.glow.join(' ')}`;

    if (key !== drawn) renderer.draw({ yaw, lit, ...colors });
    drawn = key;
    request = requestAnimationFrame(tick);
  };

  canvas.addEventListener('webglcontextlost', onFail);
  tick();

  return () => {
    cancelAnimationFrame(request);
    canvas.removeEventListener('webglcontextlost', onFail);
    renderer.dispose();
  };
}

/* The brain's body color and its glow, which the stylesheet sets on the canvas. */
function readColors(canvas: HTMLCanvasElement, probe: CanvasRenderingContext2D) {
  return { base: readColor(canvas, probe), glow: readColor(canvas, probe, 'outline-color') };
}
