import type { UIMessage } from 'ai';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { loadMessagePins, pinnedInOrder, saveMessagePin } from '../../lib/message-pins';
import { PinSync } from '../../lib/pin-sync';
import { useProjectApi } from '../../lib/project-api';

/** A failed pin's note clears itself after this long. */
const ERROR_VISIBLE_MS = 6_000;

export type PinError = { message: string; /** Counts failures, so each one is revealed once. */ id: number };

/** The chat's pinned messages, with an optimistic toggle that rolls back only what failed to save. */
export function useMessagePins(sessionId: string, messages: UIMessage[]) {
  const { fetch: api } = useProjectApi();
  const sync = useRef(new PinSync());
  const [ids, setIds] = useState<string[]>([]);
  const { error, report, dismissError } = usePinError(sessionId);

  useEffect(() => {
    const controller = new AbortController();
    sync.current = new PinSync();
    setIds([]);

    loadMessagePins(api, sessionId, controller.signal)
      .then((loaded) => {
        if (sync.current.loaded(loaded)) setIds(loaded);
      })
      .catch(() => undefined);

    return () => controller.abort();
  }, [api, sessionId]);

  const togglePin = useCallback(
    async (messageId: string) => {
      const current = sync.current;
      const change = current.begin(messageId);
      setIds(current.ids);

      try {
        const saved = await current.enqueue(() => saveMessagePin(api, sessionId, messageId, change.pinned));

        current.succeeded(saved);
      } catch (cause) {
        current.failed(change);
        report(cause instanceof Error ? cause.message : 'Could not update the pin');
      }

      // A save that answers after switching chats must not touch the new chat's pins.
      if (sync.current === current) setIds(current.ids);
    },
    [api, sessionId, report],
  );

  const pinnedIds = useMemo(() => new Set(ids), [ids]);
  const pinnedMessages = useMemo(() => pinnedInOrder(messages, ids), [messages, ids]);

  return { pinnedIds, pinnedMessages, togglePin, error, dismissError };
}

/** The latest failure, cleared after a while, on dismissal, or when the chat changes. */
function usePinError(sessionId: string) {
  const [error, setError] = useState<PinError>();

  useEffect(() => setError(undefined), [sessionId]);

  useEffect(() => {
    if (!error) return;

    const timer = setTimeout(() => setError(undefined), ERROR_VISIBLE_MS);

    return () => clearTimeout(timer);
  }, [error]);

  const report = useCallback((message: string) => {
    setError((previous) => ({ message, id: (previous?.id ?? 0) + 1 }));
  }, []);

  const dismissError = useCallback(() => setError(undefined), []);

  return { error, report, dismissError };
}
