import type { UIMessage } from 'ai';

import { richSwitchingParts } from '../../web-ui/bench/switching-history.js';

/** Alternating user and assistant turns with markdown, SQL, tables and tool payloads. */
export function seededHistory(size: number): UIMessage[] {
  return Array.from({ length: size }, (_, index) => ({
    id: `seed-${index}`,
    role: index % 2 === 0 ? 'user' : 'assistant',
    parts: richSwitchingParts(0, index),
  }));
}
