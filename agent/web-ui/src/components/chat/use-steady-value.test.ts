import { describe, expect, it } from 'vitest';

import { steadyStep, type SteadyState } from './use-steady-value';

const shown: SteadyState<string> = { value: 'Searching the code', key: 'grep', shownAt: 1000 };

describe('steady value', () => {
  it('waits out the hold before a new value replaces the shown one', () => {
    const early = steadyStep(shown, 'Reading files', 'read', 1400, 1200);

    expect(early.state).toBe(shown);
    expect(early.wakeIn).toBe(800);

    const late = steadyStep(shown, 'Reading files', 'read', 2200, 1200);

    expect(late.state).toEqual({ value: 'Reading files', key: 'read', shownAt: 2200 });
    expect(late.wakeIn).toBeUndefined();
  });

  it('keeps the shown value without waking when the same key comes back during the hold', () => {
    const step = steadyStep(shown, 'Searching the code', 'grep', 1100, 1200);

    expect(step.state).toBe(shown);
    expect(step.wakeIn).toBeUndefined();
  });
});
