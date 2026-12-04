import { envEnabled } from '../env-flag.js';

/** Output tokens per wait when `CODEBERG_PROACTIVE_TOKENS` is unset. */
export const DEFAULT_PROACTIVE_TOKENS = 4096;

const MIN_TOKENS = 256;
const MAX_TOKENS = 32_768;

export interface ProactiveConfig {
  /** Output-token budget for one think-ahead pass while the agent sleeps. */
  maxOutputTokens: number;
}

/**
 * Proactive compute is opt-in: `CODEBERG_PROACTIVE_USE=true` lets the chat
 * model think ahead while the agent sleeps on background work. Undefined
 * when off, so the sleep tool stays exactly as it was.
 */
export function proactiveConfig(env: NodeJS.ProcessEnv): ProactiveConfig | undefined {
  if (!envEnabled(env.CODEBERG_PROACTIVE_USE)) return undefined;

  return { maxOutputTokens: proactiveBudget(env) };
}

/** Output tokens per wait from `CODEBERG_PROACTIVE_TOKENS`, clamped to the supported range. */
export function proactiveBudget(env: NodeJS.ProcessEnv): number {
  const parsed = Number.parseInt(env.CODEBERG_PROACTIVE_TOKENS ?? '', 10);
  if (!Number.isFinite(parsed)) return DEFAULT_PROACTIVE_TOKENS;

  return Math.min(MAX_TOKENS, Math.max(MIN_TOKENS, parsed));
}
