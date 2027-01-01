import { errorMessage } from '../../core/errors.js';
import { containsLauncherControl, launcherReply } from '../launcher-controls.js';

const UNAVAILABLE = 'Web search service unavailable. Restart Codeberg and retry.';
const INVALID = 'Invalid web search service response. Restart Codeberg and retry.';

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
    redirect: 'error',
    method: configure ? 'PUT' : 'GET',
    headers: {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${controls.CODEBERG_SEARCH_CONTROL_TOKEN ?? ''}`,
    },
    body: configure ? JSON.stringify({ enabled }) : undefined,
    // Leave time for the settings response before the UI's 20-second deadline.
    signal,
  });

  if (!response.ok) {
    await response.body?.cancel().catch(() => {});

    throw new Error(UNAVAILABLE);
  }

  const body = await launcherReply(response);
  if (body === undefined) throw new Error(UNAVAILABLE);

  let value: unknown;
  try {
    value = JSON.parse(body);
  } catch {
    throw new Error(INVALID);
  }

  const result = validateSearchStatus(value, enabled, controls);

  if (containsLauncherControl(controls, result.message) || containsLauncherControl(controls, result.url)) {
    throw new Error(INVALID);
  }

  return result;
}

export function searchControlError(controls: NodeJS.ProcessEnv, error: unknown): SearchStatus {
  const message = errorMessage(error, UNAVAILABLE);

  return { status: 'error', message: containsLauncherControl(controls, message) ? UNAVAILABLE : message };
}

function validateSearchStatus(value: unknown, enabled: boolean, controls: NodeJS.ProcessEnv): SearchStatus {
  const input = value as Partial<SearchStatus> | null;
  if (!input || typeof input !== 'object' || !['disabled', 'starting', 'ready', 'error'].includes(input.status ?? '') ||
    (input.message !== undefined && typeof input.message !== 'string') ||
    (input.url !== undefined && typeof input.url !== 'string'))
    throw new Error(INVALID);

  if (!enabled && input.status !== 'disabled') throw new Error('Web search service did not stop. Retry.');
  if (input.status === 'ready' && !isManagedEndpoint(input.url, controls))
    throw new Error('Invalid web search service endpoint. Restart Codeberg and retry.');

  return input as SearchStatus;
}

function isManagedEndpoint(value: string | undefined, controls: NodeJS.ProcessEnv): boolean {
  if (!value) return false;

  try {
    const url = new URL(value);

    if (url.protocol !== 'http:' || url.hostname !== '127.0.0.1' || url.username || url.password) return false;

    // URL normalizes alternate loopback spellings before comparing the destination.
    const bridges = [controls.CODEBERG_SEARCH_CONTROL_URL, controls.CODEBERG_UPDATE_CONTROL_URL];

    return !bridges.some((bridge) => bridge && new URL(bridge).origin === url.origin);
  } catch {
    return false;
  }
}
