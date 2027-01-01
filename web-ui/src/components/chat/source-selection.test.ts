import { expect, it } from 'vitest';

import { openedInside } from './source-selection';

it('tells a chip inside the Activity panel from one in the transcript or with no panel open', () => {
  const inPanel = {} as Node;
  const inTranscript = {} as Node;
  const panel = { contains: (node: Node | null) => node === inPanel };

  expect(openedInside(inPanel, panel)).toBe(true);
  expect(openedInside(inTranscript, panel)).toBe(false);
  expect(openedInside(inPanel, null)).toBe(false);
  expect(openedInside(undefined, panel)).toBe(false);
});
