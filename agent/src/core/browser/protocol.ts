interface BrowserResult {
  status: 'completed' | 'incomplete' | 'error';
  result: string;
  urls?: string[];
  session_id?: string;
  kept_open?: boolean;
}

export interface BrowserTaskOptions {
  session_id?: string;
  keep_open?: boolean;
}

/** Tokens the Browser Use agent spent on one task; input includes cached input. */
export interface BrowserUsage {
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
}

/** Receives a task's usage with the browser model as provider:model. */
export type BrowserUsageSink = (model: string, usage: BrowserUsage) => Promise<void> | void;

export interface WorkerResult extends BrowserResult {
  keepOpen: boolean;
  usage?: BrowserUsage;
}

const USAGE_FIELDS = ['inputTokens', 'outputTokens', 'cacheReadTokens', 'cacheWriteTokens'] as const;

export function parseWorkerResult(line: string): WorkerResult {
  let value: WorkerResult;
  try {
    value = JSON.parse(line);
  } catch {
    throw new Error('Invalid Browser Use worker response.');
  }
  if (!value || !['completed', 'incomplete', 'error'].includes(value.status) || typeof value.result !== 'string' ||
    value.result.length > 40_000 || typeof value.keepOpen !== 'boolean' ||
    (value.urls !== undefined && (!Array.isArray(value.urls) || value.urls.length > 50 ||
      value.urls.some((url) => typeof url !== 'string'))) ||
    (value.usage !== undefined && !validUsage(value.usage))) throw new Error('Invalid Browser Use worker response.');

  return { status: value.status, result: value.result.slice(0, 20_000), urls: value.urls, keepOpen: value.keepOpen,
    ...(value.usage ? { usage: value.usage } : {}) };
}

function validUsage(usage: unknown): usage is BrowserUsage {
  const counts = usage as Record<string, unknown> | null;

  return Boolean(counts) && typeof counts === 'object' &&
    USAGE_FIELDS.every((field) => Number.isSafeInteger(counts![field]) && Number(counts![field]) >= 0);
}
