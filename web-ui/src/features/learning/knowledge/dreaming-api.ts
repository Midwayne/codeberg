import type { DreamingDashboard } from './dreaming-review';
import type { DreamingDecision, DreamingReport } from './dreaming-types';
import { jsonInit, readJson } from '@/shared/api/http';
export type { DreamingDashboard, DreamingDecision, DreamingReport };

export async function dreamingRequest<T>(fetcher: typeof fetch, path = '', body?: unknown): Promise<T> {
  const signal = AbortSignal.timeout(10_000);
  const init = body === undefined ? { signal } : jsonInit('POST', body, { signal });
  const response = await fetcher(`/api/learning/dreaming${path}`, init);

  return readJson<T>(response, 'Daily report request failed.');
}
