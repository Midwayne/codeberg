import type { UIMessage } from 'ai';
import { expect, it } from 'vitest';

import { sameRailInputs } from './rail-inputs';

it('skips updates only while the same last reply streams and every earlier message is unchanged', () => {
  const question: UIMessage = { id: 'q', role: 'user', parts: [] };
  const answer: UIMessage = { id: 'a', role: 'assistant', parts: [] };
  const props = { scrollRef: { current: null }, messages: [question, answer] };

  expect(sameRailInputs(props, { ...props, messages: [question, { ...answer }] })).toBe(true);
  expect(sameRailInputs(props, { ...props, messages: [{ ...question }, answer] })).toBe(false);
  expect(sameRailInputs(props, { ...props, messages: [question] })).toBe(false);
  expect(sameRailInputs(props, { ...props, messages: [question, { ...answer, id: 'b' }] })).toBe(false);
  expect(sameRailInputs(props, { ...props, messages: [question, { ...answer, role: 'user' }] })).toBe(false);
  expect(sameRailInputs(props, { ...props, onNavigate: () => {} })).toBe(false);
  expect(sameRailInputs(props, { ...props, scrollRef: { current: null } })).toBe(false);
});
