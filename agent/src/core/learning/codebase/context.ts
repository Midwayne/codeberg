import type { ModelMessage } from 'ai';

import { totalTokens } from '../../history-tokens.js';

const OMITTED = '[omitted to fit the context window; read it again if you still need it]';

/**
 * The messages with the oldest tool results replaced by a short marker until
 * their estimated size is at most `limit` tokens. Calls and the agent's own
 * reasoning stay, so it knows what it already read. Results go oldest
 * first, so the newest is kept unless the study is still over the limit
 * without every older one; then it goes too, so the request stays in budget.
 */
export function fitStudyContext(messages: readonly ModelMessage[], limit: number): ModelMessage[] {
  const fitted = [...messages];
  let tokens = totalTokens(fitted);

  for (let index = 0; index < fitted.length && tokens > limit; index++) {
    const message = fitted[index]!;
    if (message.role !== 'tool' || message.content.every(isOmitted)) continue;

    const before = totalTokens([message]);
    fitted[index] = omitResults(message);
    tokens -= before - totalTokens([fitted[index]!]);
  }

  return fitted;
}

function omitResults(message: Extract<ModelMessage, { role: 'tool' }>): ModelMessage {
  return {
    ...message,
    content: message.content.map((part) =>
      part.type === 'tool-result' ? { ...part, output: { type: 'text' as const, value: OMITTED } } : part),
  };
}

function isOmitted(part: Extract<ModelMessage, { role: 'tool' }>['content'][number]): boolean {
  return part.type !== 'tool-result' || (part.output.type === 'text' && part.output.value === OMITTED);
}
