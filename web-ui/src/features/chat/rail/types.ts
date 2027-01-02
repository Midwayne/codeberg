import type { UIMessage } from 'ai';
import type { Dispatch, RefObject, SetStateAction } from 'react';

import type { ContentMarker, MarkerLayout, UserMarker } from './rail-model';

export type MessageRailOptions = {
  scrollRef: { current: HTMLElement | null };
  messages: UIMessage[];
  /** Fired before a tick scrolls the transcript, so the parent can pause pin-to-bottom. */
  onNavigate?: () => void;
};

export type RailLayoutOptions = Pick<MessageRailOptions, 'scrollRef' | 'messages'> & {
  setActiveId: Dispatch<SetStateAction<string | null>>;
  markersRef: RefObject<ContentMarker[]>;
  railRef: RefObject<HTMLElement | null>;
  setTrackHeight: Dispatch<SetStateAction<number>>;
  users: UserMarker[];
  setContentMarkers: Dispatch<SetStateAction<(ContentMarker & { fraction: number })[]>>;
  contentMarkers: (ContentMarker & { fraction: number })[];
  trackHeight: number;
};

export type RailNavigationOptions = Pick<MessageRailOptions, 'scrollRef' | 'onNavigate'> & {
  railRef: RefObject<HTMLElement | null>;
  laid: MarkerLayout[];
};
