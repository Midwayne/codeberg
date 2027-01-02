import type { MessageRailOptions } from './use-message-rail';

/** The last reply cannot move earlier prompts. ResizeObserver tracks changes to transcript height. */
export function sameRailInputs(prev: MessageRailOptions, next: MessageRailOptions) {
  if (prev.scrollRef !== next.scrollRef || prev.onNavigate !== next.onNavigate) return false;
  if (prev.messages === next.messages) return true;
  if (prev.messages.length !== next.messages.length) return false;

  const last = prev.messages.at(-1);
  const reply = next.messages.at(-1);
  if (last?.role !== 'assistant' || reply?.role !== 'assistant' || last.id !== reply.id) return false;

  for (let index = 0; index < prev.messages.length - 1; index++) {
    if (prev.messages[index] !== next.messages[index]) return false;
  }

  return true;
}
