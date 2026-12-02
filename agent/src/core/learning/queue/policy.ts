import { LearningFailure } from '../failure.js';
import type { FailureCategory } from '../types.js';

export const DEFAULT_LEASE_MS = 10 * 60_000;

export const BACKOFF_MS = [60_000, 5 * 60_000, 15 * 60_000, 60 * 60_000, 4 * 60 * 60_000];

export const MAX_ATTEMPTS = 5;

/** After using up its attempts for a temporary reason, a job waits 1h, 2h, 4h, ... and tries again. */
export const OUTAGE_COOLDOWN_MS = 60 * 60_000;

export const MAX_RETRY_CYCLES = 5;

export function isProcessAlive(pid: number): boolean {
  if (!Number.isSafeInteger(pid) || pid <= 0) return true;

  try {
    process.kill(pid, 0);

    return true;
  } catch (error) {
    return (error as NodeJS.ErrnoException).code !== 'ESRCH';
  }
}

/**
 * Failures that clearly come from outside the job: they are retried after a
 * cool-down. Unrecognized errors (MODEL_ERROR) and missing files may fail the
 * same way every time, and a job that keeps crashing the process would crash it
 * again, so those are never retried as outages.
 */
export function isOutage(category: FailureCategory | undefined): boolean {
  return (
    category === 'NETWORK_ERROR' ||
    category === 'RATE_LIMITED' ||
    category === 'PROVIDER_UNAVAILABLE'
  );
}

export function isTransientFailure(category: FailureCategory): boolean {
  return category !== 'PERMANENT_ERROR';
}

export function classifyFailure(error: unknown): FailureCategory {
  if (error instanceof LearningFailure) return error.category;

  const status = Number((error as { statusCode?: unknown } | null)?.statusCode);
  if (status === 429) return 'RATE_LIMITED';

  // Fixable outside the job: the provider recovers, or the user fixes the key.
  if (status >= 500 || status === 401 || status === 403) return 'PROVIDER_UNAVAILABLE';

  // Errors from providers, git and the filesystem are classified by their text.
  const text = String(error).toLowerCase();
  if (/permanent_error/.test(text)) return 'PERMANENT_ERROR';

  if (/rate.?limit|\b429\b/.test(text)) return 'RATE_LIMITED';

  // Only unambiguous phrases: a bare number could be a path, an index or a line.
  if (/overloaded|service unavailable|bad gateway|gateway timeout/.test(text))
    return 'PROVIDER_UNAVAILABLE';

  if (/network|fetch failed|econn|enotfound|timeout|offline/.test(text)) return 'NETWORK_ERROR';

  if (/repository|enoent/.test(text)) return 'REPOSITORY_UNAVAILABLE';

  if (/invalid[_ ]response|invalid json|schema/.test(text)) return 'INVALID_RESPONSE';

  return 'MODEL_ERROR';
}
