import type { UIMessage } from 'ai';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { loadMessagePins, pinnedInOrder, saveMessagePin } from '../../lib/message-pins';
import { useProjectApi } from '../../lib/project-api';

/** The chat's pinned messages, with an optimistic toggle that rolls back when saving fails. */
export function useMessagePins(sessionId: string, messages: UIMessage[]) {
  const { fetch: api } = useProjectApi();
  const [ids, setIds] = useState<string[]>([]);
  const [error, setError] = useState<string>();

  // The toggle reads the latest ids without becoming a new callback, so message rows stay memoized.
  const idsRef = useRef(ids);
  idsRef.current = ids;

  useEffect(() => {
    const controller = new AbortController();
    setIds([]);
    setError(undefined);

    loadMessagePins(api, sessionId, controller.signal)
      .then(setIds)
      .catch(() => undefined);

    return () => controller.abort();
  }, [api, sessionId]);

  const togglePin = useCallback(
    async (messageId: string) => {
      const previous = idsRef.current;
      const pinned = !previous.includes(messageId);

      setError(undefined);
      setIds(pinned ? [...previous, messageId] : previous.filter((id) => id !== messageId));

      try {
        setIds(await saveMessagePin(api, sessionId, messageId, pinned));
      } catch (cause) {
        setIds(previous);
        setError(cause instanceof Error ? cause.message : 'Could not update the pin');
      }
    },
    [api, sessionId],
  );

  const pinnedIds = useMemo(() => new Set(ids), [ids]);
  const pinnedMessages = useMemo(() => pinnedInOrder(messages, ids), [messages, ids]);

  return { pinnedIds, pinnedMessages, togglePin, error };
}
