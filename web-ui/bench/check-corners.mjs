import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';

// Apple's continuous corner (UIBezierPath roundedRect, as measured from iOS),
// top-left corner, unit radius. Cubic segments joined by two short lines.
const E = 1.52866483;
const APPLE = [
  [[0, E], [0, 1.08849299], [0, 0.86840701], [0.065496, 0.66993427]],
  [[0.065496, 0.66993427], [0.074911, 0.63149399]],
  [[0.074911, 0.63149399], [0.16906001, 0.37282401], [0.37282401, 0.16906001], [0.63149399, 0.074911]],
  [[0.63149399, 0.074911], [0.66993427, 0.065496]],
  [[0.66993427, 0.065496], [0.86840701, 0], [1.08849299, 0], [E, 0]],
];

const R = 600;
const SIZE = 1000;
const LIMIT = 0.005;

const css = await readFile(new URL('../src/styles/index.css', import.meta.url), 'utf8');
const shape = css.match(/--corner-shape:\s*superellipse\(([\d.]+)\)/)?.[1];
const scale = css.match(/@supports[^{]*\{\s*:root\s*\{\s*--corner-scale:\s*([\d.]+)/)?.[1];

assert.ok(shape && scale, 'index.css must set --corner-shape: superellipse(K) and a supported --corner-scale');

function applePoints(steps = 400) {
  const points = [];

  for (const segment of APPLE) {
    for (let i = 0; i <= steps; i += 1) {
      const t = i / steps;
      const weights = segment.length === 2
        ? [1 - t, t]
        : [(1 - t) ** 3, 3 * (1 - t) ** 2 * t, 3 * (1 - t) * t ** 2, t ** 3];

      points.push([0, 1].map((axis) => segment.reduce((sum, point, k) => sum + weights[k] * point[axis], 0)));
    }
  }

  return points;
}

// Edge position per row and per column, from anti-aliased coverage sums.
async function measure(page, k) {
  await page.setContent(`<style>html,body{margin:0;background:#fff}</style>
    <div style="width:1400px;height:1400px;background:#000;border-radius:${R}px;corner-shape:superellipse(${k})"></div>`);

  const png = await page.screenshot({ clip: { x: 0, y: 0, width: SIZE, height: SIZE } });

  return page.evaluate(async ({ data, size }) => {
    const image = new Image();
    image.src = `data:image/png;base64,${data}`;
    await image.decode();

    const canvas = new OffscreenCanvas(size, size);
    const context = canvas.getContext('2d');
    context.drawImage(image, 0, 0);
    const pixels = context.getImageData(0, 0, size, size).data;

    const rows = new Array(size).fill(size);
    const cols = new Array(size).fill(size);

    for (let y = 0; y < size; y += 1) {
      for (let x = 0; x < size; x += 1) {
        const ink = 1 - pixels[(y * size + x) * 4] / 255;
        rows[y] -= ink;
        cols[x] -= ink;
      }
    }

    return { rows, cols };
  }, { data: png.toString('base64'), size: SIZE });
}

function edgeAt(values, at) {
  const index = Math.min(Math.max(at - 0.5, 0), values.length - 1.001);
  const low = Math.floor(index);

  return values[low] + (values[low + 1] - values[low]) * (index - low);
}

// Worst distance from Apple's curve to the rendered edge, as a fraction of r.
function maxError(edge, ratio, apple) {
  const r = R / ratio;
  let worst = 0;

  for (const [ux, uy] of apple) {
    const x = ux * r;
    const y = uy * r;
    const dx = Math.abs(edgeAt(edge.rows, y) - x);
    const dy = Math.abs(edgeAt(edge.cols, x) - y);
    const distance = dx && dy ? (dx * dy) / Math.hypot(dx, dy) : 0;

    worst = Math.max(worst, distance / r);
  }

  return worst;
}

function bestRatio(edge, apple) {
  let low = 1;
  let high = 1.6;

  for (let i = 0; i < 40; i += 1) {
    const a = low + (high - low) / 3;
    const b = high - (high - low) / 3;

    if (maxError(edge, a, apple) < maxError(edge, b, apple)) high = b;
    else low = a;
  }

  return (low + high) / 2;
}

const playwright = await import(process.env.PLAYWRIGHT_MODULE ?? 'playwright');
const { chromium } = playwright.chromium ? playwright : playwright.default;
const browser = await chromium.launch({ headless: true,
  ...(process.env.CHROMIUM_EXECUTABLE ? { executablePath: process.env.CHROMIUM_EXECUTABLE } : {}) });

try {
  const page = await browser.newPage({ viewport: { width: 1400, height: 1400 }, deviceScaleFactor: 1 });
  const apple = applePoints();
  const edge = await measure(page, shape);
  const error = maxError(edge, Number(scale), apple);

  console.log(`superellipse(${shape}) at ${scale}x: max ${(100 * error).toFixed(3)}% of the corner radius from Apple's curve`);

  if (process.env.CORNER_SWEEP) {
    for (let k = 1.2; k <= 1.5001; k += 0.01) {
      const swept = await measure(page, k.toFixed(2));
      const ratio = bestRatio(swept, apple);

      console.log(`  superellipse(${k.toFixed(2)}) best at ${ratio.toFixed(3)}x: max ${(100 * maxError(swept, ratio, apple)).toFixed(3)}%`);
    }
  }

  assert.ok(error <= LIMIT, `corner strays ${(100 * error).toFixed(3)}% of the radius; limit is ${100 * LIMIT}%`);
} finally {
  await browser.close();
}
