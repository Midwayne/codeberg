import { expect, it } from 'vitest';

import { REST_YAW, yawAt } from './learning-brain-motion';

it('holds the brain at rest while the rods light, then turns it once per cycle', () => {
  expect(yawAt(0)).toBe(REST_YAW);
  expect(yawAt(0.56 * 4200)).toBe(REST_YAW);

  expect(yawAt(0.745 * 4200)).toBeCloseTo(REST_YAW + Math.PI);
  expect(yawAt(0.95 * 4200)).toBeCloseTo(REST_YAW + 2 * Math.PI);

  expect(yawAt(4200 + 100)).toBe(REST_YAW);
});
