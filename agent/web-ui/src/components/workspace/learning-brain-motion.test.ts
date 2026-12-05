import { expect, it } from 'vitest';

import { REST_YAW, sweepFrom, yawAt } from './learning-brain-motion';

it('holds the brain at rest while the grooves light, then turns it once per cycle', () => {
  expect(yawAt(0)).toBe(REST_YAW);
  expect(yawAt(0.56 * 4200)).toBe(REST_YAW);

  expect(yawAt(0.745 * 4200)).toBeCloseTo(REST_YAW + Math.PI);
  expect(yawAt(0.95 * 4200)).toBeCloseTo(REST_YAW + 2 * Math.PI);

  expect(yawAt(4200 + 100)).toBe(REST_YAW);
});

it('reads the sweep from the cycle, clamped, and lights every groove without one', () => {
  expect(sweepFrom('0.4')).toBeCloseTo(0.4);
  expect(sweepFrom('1.3')).toBe(1);
  expect(sweepFrom('-0.2')).toBe(0);
  expect(sweepFrom('')).toBe(1);
});
