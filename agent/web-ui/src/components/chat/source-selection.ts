import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';

import type { Citation } from '../../lib/citations';

/** Which citation the source panel shows; `null` keeps it closed. */
export type SourceSelection = {
  citation: Citation | null;
  open: (citation: Citation, opener?: HTMLElement) => void;
  close: (options?: { restoreFocus?: boolean }) => void;
};

/* No provider (docs, dialogs): citations keep their copy-on-click fallback. */
export const SourceSelectionContext = createContext<SourceSelection | null>(null);

export function useSourceSelection(): SourceSelection | null {
  return useContext(SourceSelectionContext);
}

/** Whether a citation chip sits inside a panel, such as a subagent's answer in Activity. */
export function openedInside(opener: Node | undefined, panel: Pick<Node, 'contains'> | null): boolean {
  return Boolean(opener && panel?.contains(opener));
}

/*
 * Opening another citation swaps the file in place. Closing returns focus to the chip that
 * opened it, after the render that closes the panel: a chip inside a hidden Activity panel can
 * take focus only once that panel shows again.
 */
export function useSourceSelectionState(): SourceSelection {
  const [citation, setCitation] = useState<Citation | null>(null);
  const opener = useRef<HTMLElement | null>(null);
  const refocus = useRef(false);

  const open = useCallback((next: Citation, element?: HTMLElement) => {
    opener.current = element ?? null;

    setCitation(next);
  }, []);

  const close = useCallback(({ restoreFocus = true }: { restoreFocus?: boolean } = {}) => {
    refocus.current = restoreFocus;

    setCitation(null);
  }, []);

  useEffect(() => {
    if (citation) return;

    if (refocus.current && opener.current?.isConnected) opener.current.focus({ preventScroll: true });

    refocus.current = false;
    opener.current = null;
  }, [citation]);

  return useMemo(() => ({ citation, open, close }), [citation, open, close]);
}
