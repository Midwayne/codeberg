import { useProjectApi } from '@/features/projects/project-api';
import type { UIMessage } from 'ai';

import { useEffect, useMemo, useRef, useState } from 'react';
import { rankChatResults, searchChats, type ChatSearchResult, type ChatSearchScope } from './chat-search-api';
import { errorMessage } from '@/shared/api/errors';

/** Server hits, tagged with the query and scope that produced them. */
type RemoteHits = { query: string; scope: ChatSearchScope; hits: ChatSearchResult[] };

export type ChatSearchOptions = {
  open: boolean;
  onClose: () => void;
  onSelect: (id: string, messageId?: string) => void;
  currentId: string;
  currentTitle: string;
  currentMessages: readonly UIMessage[];
  currentFlags: Pick<ChatSearchResult, 'archived' | 'pinned'>;
};

export function useChatSearch({
  open,
  onClose,
  onSelect,
  currentId,
  currentTitle,
  currentMessages,
  currentFlags,
}: ChatSearchOptions) {
  const { fetch: api } = useProjectApi();
  // Server hits stay inside the hook; the view gets the ranked results.
  const { setRemote, remote, ...focus } = useSearchFocus({ open });
  const { query, scope, resultsRef, active } = focus;

  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  useRemoteSearch({ query, scope, open, setLoading, setError, api, setRemote });

  const { current, others } = useRankedChatResults({
    query,
    currentId,
    currentTitle,
    currentMessages,
    remote,
    currentFlags,
    scope,
  });

  const all = [...current, ...others];
  useSearchResultScroll({ resultsRef, active, remote, query });

  if (!open) return null;

  // A new scope starts the highlight at its first result.
  const setScope = (next: ChatSearchScope) => {
    focus.setScope(next);
    focus.setActive(0);
  };

  return { ...focus, onClose, current, all, choose: selectAndClose(onSelect, onClose), loading, error, others, setScope };
}

type RemoteSearchOptions = Pick<Parameters<typeof useChatSearch>[0], 'open'> & {
  query: string;
  scope: ChatSearchScope;
  setLoading: React.Dispatch<React.SetStateAction<boolean>>;
  setError: React.Dispatch<React.SetStateAction<string>>;
  api: typeof fetch;
  setRemote: React.Dispatch<React.SetStateAction<RemoteHits>>;
};

function useRemoteSearch({ query, scope, open, setLoading, setError, api, setRemote }: RemoteSearchOptions) {
  useEffect(() => {
    const term = query.trim();
    // A pinned scope lists everything pinned before anything is typed.
    if (!open || (!term && scope === 'all')) {
      setLoading(false);
      return;
    }
    const controller = new AbortController();
    setLoading(true);
    setError('');
    const timer = window.setTimeout(() => {
      void searchChats(term, controller.signal, api, scope)
        .then((hits) => {
          setRemote({ query: term, scope, hits });
          setLoading(false);
        })
        .catch((reason: unknown) => {
          if (controller.signal.aborted) return;
          setError(errorMessage(reason, 'Search failed'));
          setLoading(false);
        });
    }, 180);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [open, query, scope, api]);
}

type SearchFocusOptions = Pick<Parameters<typeof useChatSearch>[0], 'open'>;

function useSearchFocus({ open }: SearchFocusOptions) {
  const [query, setQuery] = useState('');

  const [scope, setScope] = useState<ChatSearchScope>('all');

  const [remote, setRemote] = useState<RemoteHits>({ query: '', scope: 'all', hits: [] });

  const [active, setActive] = useState(0);

  const inputRef = useRef<HTMLInputElement>(null);

  const resultsRef = useRef<HTMLDivElement>(null);

  const dialogRef = useRef<HTMLElement>(null);

  useEffect(() => {
    if (open) inputRef.current?.focus();
    else {
      setQuery('');
      setScope('all');
      setRemote({ query: '', scope: 'all', hits: [] });
      setActive(0);
    }
  }, [open]);

  return { query, setRemote, remote, resultsRef, active, dialogRef, setActive, inputRef, setQuery, scope, setScope };
}

type RankedChatResultsOptions = Pick<
  Parameters<typeof useChatSearch>[0],
  'currentId' | 'currentTitle' | 'currentMessages' | 'currentFlags'
> & { query: string; remote: RemoteHits; scope: ChatSearchScope };

function useRankedChatResults({
  query,
  currentId,
  currentTitle,
  currentMessages,
  remote,
  currentFlags,
  scope,
}: RankedChatResultsOptions) {
  const { current, others } = useMemo(
    () =>
      rankChatResults(
        query,
        currentId,
        currentTitle,
        currentMessages,
        remote.query === query.trim() && remote.scope === scope ? remote.hits : [],
        currentFlags,
        scope,
      ),
    [query, currentId, currentTitle, currentMessages, remote, currentFlags, scope],
  );

  return { current, others };
}

type SearchResultScrollOptions = {
  resultsRef: React.RefObject<HTMLDivElement | null>;
  active: number;
  remote: RemoteHits;
  query: string;
};

function useSearchResultScroll({ resultsRef, active, remote, query }: SearchResultScrollOptions) {
  useEffect(() => {
    resultsRef.current?.querySelector(`[data-search-index="${active}"]`)?.scrollIntoView({ block: 'nearest' });
  }, [active, remote, query]);
}

function selectAndClose(onSelect: ChatSearchOptions['onSelect'], onClose: ChatSearchOptions['onClose']) {
  return (item: ChatSearchResult) => {
    onSelect(item.id, item.messageId);
    onClose();
  };
}
