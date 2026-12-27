import type { ChatTransport, UIMessage } from 'ai';

type SendOptions = Parameters<ChatTransport<UIMessage>['sendMessages']>[0];
type RequestOptions = Pick<SendOptions, 'messages' | 'trigger' | 'messageId'> & { id: string; body?: object };

/**
 * The body of a chat request. A chat whose history the server already owns sends the
 * ordered message ids and only the messages after the last answer, which the server may
 * not have yet; the server rebuilds the rest from its own copy.
 */
export function runRequestBody({ id, messages, trigger, messageId, body }: RequestOptions, serverHistory: boolean) {
  if (!serverHistory) return { ...body, id, messages, trigger, messageId };

  let lastAnswer = messages.length - 1;
  while (lastAnswer >= 0 && messages[lastAnswer]!.role !== 'assistant') lastAnswer--;

  return {
    ...body,
    id,
    trigger,
    messageId,
    history: messages.map((message) => message.id),
    messages: messages.slice(lastAnswer + 1),
  };
}

/** Where a run's status is read, by run id once known, else by the request that started it. */
export function runStatusUrl(chatId: string, runId?: string, requestId?: string): string {
  const identity = runId ? `runId=${encodeURIComponent(runId)}`
    : requestId ? `requestId=${encodeURIComponent(requestId)}` : '';

  // Tool results arrive in the event stream. Retry and resume need only status and replay metadata.
  return `/api/chat/${encodeURIComponent(chatId)}/run?tools=0${identity ? `&${identity}` : ''}`;
}

/** Where a run's events resume, after the ones already consumed. */
export function runStreamUrl(chatId: string, runId: string | undefined, after: number): string {
  const query = runId ? `runId=${encodeURIComponent(runId)}&after=${after}` : 'after=0';

  return `/api/chat/${encodeURIComponent(chatId)}/stream?${query}`;
}
