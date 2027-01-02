import { useEffect, useState } from 'react';

import { readJson } from '@/shared/api/http';
import { sourceErrorMessage } from './source-notices';
import { useProjectApi } from '@/features/projects/project-api';
import type { Citation } from './citations';

/** The file behind a citation, as `/api/source` returns it. */
export type CitedSource = {
  repo: string;
  path: string;
  content: string;
  startLine: number;
  totalLines: number;
  /** Set when the read limit cut the content short, possibly mid-line. */
  truncated?: boolean;
  /** Other repos holding the same path; the server picked the one whose copy has the cited lines. */
  alsoIn?: string[];
};

export type CitedSourceState =
  | { status: 'loading' }
  | { status: 'ready'; source: CitedSource }
  | { status: 'error'; message: string };

type StoredState = { request: string; state: CitedSourceState };

const loading: CitedSourceState = { status: 'loading' };

/*
 * The effect that starts a new read runs after the first paint with the new citation, so the
 * stored state can still belong to the previous one. Tagging it with its request keeps that
 * stale file from showing, even for one frame, under the new header.
 */
export function stateForRequest(stored: StoredState, request: string): CitedSourceState {
  return stored.request === request ? stored.state : loading;
}

/* Loads the cited file; a newer citation cancels the read for the previous one. */
export function useCitedSource(citation: Citation, line: number): CitedSourceState {
  const { fetch } = useProjectApi();
  const request = `${citation.path}:${line}`;
  const [stored, setStored] = useState<StoredState>({ request, state: loading });

  useEffect(() => {
    const controller = new AbortController();
    const query = new URLSearchParams({ path: citation.path, line: String(line) });
    const settle = (state: CitedSourceState) => setStored({ request, state });

    fetch(`/api/source?${query}`, { signal: controller.signal })
      .then((response) => readJson<CitedSource>(response, 'Unable to open this file.'))
      .then((source) => settle({ status: 'ready', source }))
      .catch((error: unknown) => {
        if (controller.signal.aborted) return;

        settle({ status: 'error', message: sourceErrorMessage(error) });
      });

    return () => controller.abort();
  }, [fetch, citation.path, line, request]);

  return stateForRequest(stored, request);
}
