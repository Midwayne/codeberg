import type { useMessageRail } from './use-message-rail';
import { useCallback, useEffect, useLayoutEffect, useMemo } from 'react';

import {
  activeMarkerId,
  layoutMarkers,
  type ContentMarker,
  type UserMarker,
} from '../../lib/message-rail';

import { measureMarkers } from './rail-geometry';

type RailLayoutOptions = Pick<Parameters<typeof useMessageRail>[0], 'scrollRef' | 'messages'> & {
  setActiveId: React.Dispatch<React.SetStateAction<string | null>>;
  markersRef: React.RefObject<ContentMarker[]>;
  railRef: React.RefObject<HTMLElement | null>;
  setTrackHeight: React.Dispatch<React.SetStateAction<number>>;
  users: UserMarker[];
  setContentMarkers: React.Dispatch<React.SetStateAction<(ContentMarker & { fraction: number })[]>>;
  contentMarkers: (ContentMarker & { fraction: number })[];
  trackHeight: number;
};

export function useRailLayout({
  scrollRef,
  setActiveId,
  markersRef,
  railRef,
  setTrackHeight,
  users,
  setContentMarkers,
  messages,
  contentMarkers,
  trackHeight,
}: RailLayoutOptions) {
  const { syncActive } = useActiveRailMarker({ scrollRef, setActiveId, markersRef });

  const measure = useCallback(() => {
    const root = scrollRef.current;
    const rail = railRef.current;
    if (!root) return;
    if (rail) setTrackHeight(rail.clientHeight);

    const next = measureMarkers(root, users);
    markersRef.current = next;
    setContentMarkers(next);
    syncActive();
  }, [scrollRef, users, syncActive]);
  useRailObservers({ measure, messages, scrollRef, railRef, syncActive });

  const laid = useMemo(
    () =>
      layoutMarkers(
        contentMarkers.map((m) => ({ id: m.id, fraction: m.fraction })),
        trackHeight,
      ),
    [contentMarkers, trackHeight],
  );

  return { laid };
}

type ActiveRailMarkerOptions = Pick<
  Parameters<typeof useRailLayout>[0],
  'scrollRef' | 'setActiveId' | 'markersRef'
>;

function useActiveRailMarker({ scrollRef, setActiveId, markersRef }: ActiveRailMarkerOptions) {
  const syncActive = useCallback(() => {
    const root = scrollRef.current;
    if (!root) return;
    setActiveId(activeMarkerId(markersRef.current, root.scrollTop, root.clientHeight, root.scrollHeight));
  }, [scrollRef]);

  return { syncActive };
}

type RailObserversOptions = Pick<Parameters<typeof useRailLayout>[0], 'messages' | 'scrollRef' | 'railRef'> & {
  measure: () => void;
  syncActive: () => void;
};

function useRailObservers({ measure, messages, scrollRef, railRef, syncActive }: RailObserversOptions) {
  useLayoutEffect(() => {
    measure();
  }, [measure, messages]);

  useEffect(() => {
    const root = scrollRef.current;
    const rail = railRef.current;
    if (!root) return;

    const ro = new ResizeObserver(() => measure());
    ro.observe(root);
    // The chat actions can change transcript padding without changing the content box.
    if (root.firstElementChild) ro.observe(root.firstElementChild, { box: 'border-box' });
    if (rail) ro.observe(rail);

    root.addEventListener('scroll', syncActive, { passive: true });
    window.addEventListener('resize', measure);
    return () => {
      ro.disconnect();
      root.removeEventListener('scroll', syncActive);
      window.removeEventListener('resize', measure);
    };
  }, [measure, scrollRef, syncActive]);
}
