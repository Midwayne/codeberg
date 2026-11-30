import { createContext, useCallback, useContext, useId, useMemo, useRef, useState } from 'react';

/** Which reply's activity the side panel shows; `null` keeps the panel closed. */
export type ActivitySelection = {
  panelId: string;
  openKey: string | null;
  toggle: (key: string, opener?: HTMLElement) => void;
  close: (options?: { restoreFocus?: boolean }) => void;
};

const closed: ActivitySelection = { panelId: '', openKey: null, toggle: () => {}, close: () => {} };

export const ActivitySelectionContext = createContext<ActivitySelection>(closed);

export function useActivitySelection(): ActivitySelection {
  return useContext(ActivitySelectionContext);
}

/*
 * One selection per chat view; the panel opens only when the user asks for it.
 * Closing returns focus to the chip that opened it, when that chip is still there.
 */
export function useActivitySelectionState(): ActivitySelection {
  const panelId = useId();
  const [openKey, setOpenKey] = useState<string | null>(null);
  const opener = useRef<HTMLElement | null>(null);

  const toggle = useCallback((key: string, element?: HTMLElement) => {
    opener.current = element ?? null;

    setOpenKey((current) => (current === key ? null : key));
  }, []);

  const close = useCallback(({ restoreFocus = true }: { restoreFocus?: boolean } = {}) => {
    setOpenKey(null);

    if (restoreFocus && opener.current?.isConnected) opener.current.focus({ preventScroll: true });

    opener.current = null;
  }, []);

  return useMemo(() => ({ panelId, openKey, toggle, close }), [panelId, openKey, toggle, close]);
}
