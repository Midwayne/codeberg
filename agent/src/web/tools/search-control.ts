import { errorMessage } from '../../core/errors.js';

export type SearchOperation = 'configure' | { kind: 'inspect'; signal?: AbortSignal };

type SearchStatus = { status: 'disabled' | 'starting' | 'ready' | 'error'; url?: string; message?: string };

export async function searchStatus(
  controls: NodeJS.ProcessEnv,
  fetch: typeof globalThis.fetch,
  enabled: boolean,
  operation: SearchOperation,
): Promise<SearchStatus> {
  const configure = operation === 'configure';
  const timeout = AbortSignal.timeout(5000);
  const signal = !configure && operation.signal ? AbortSignal.any([timeout, operation.signal]) : timeout;

  const response = await fetch(controls.CODEBERG_SEARCH_CONTROL_URL!, {
    method: configure ? 'PUT' : 'GET',
    headers: {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${controls.CODEBERG_SEARCH_CONTROL_TOKEN ?? ''}`,
    },
    body: configure ? JSON.stringify({ enabled }) : undefined,
    // Leave time for the settings response before the UI's 20-second deadline.
    signal,
  });

  if (!response.ok) throw new Error('Web search service unavailable. Restart Codeberg and retry.');

  return validateSearchStatus(await response.json(), enabled);
}

export function searchControlError(error: unknown): SearchStatus {
  return { status: 'error', message: errorMessage(error, 'Web search service unavailable. Restart Codeberg and retry.') };
}

function validateSearchStatus(value: unknown, enabled: boolean): SearchStatus {
  const input = value as Partial<SearchStatus> | null;
  if (!input || typeof input !== 'object' || !['disabled', 'starting', 'ready', 'error'].includes(input.status ?? '') ||
    (input.message !== undefined && typeof input.message !== 'string') ||
    (input.url !== undefined && typeof input.url !== 'string'))
    throw new Error('Invalid web search service response. Restart Codeberg and retry.');

  if (!enabled && input.status !== 'disabled') throw new Error('Web search service did not stop. Retry.');
  if (input.status === 'ready' && !isManagedEndpoint(input.url))
    throw new Error('Invalid web search service endpoint. Restart Codeberg and retry.');

  return input as SearchStatus;
}

function isManagedEndpoint(value: string | undefined): boolean {
  if (!value) return false;

  try {
    const url = new URL(value);

    return url.protocol === 'http:' && url.hostname === '127.0.0.1' && !url.username && !url.password;
  } catch {
    return false;
  }
}
