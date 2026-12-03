import { backgroundContext } from '../background/context.js';

type Steps = ReadonlyArray<{ usage?: { outputTokens?: number | undefined } }>;

/**
 * Record the output tokens the main agent has generated this turn, before
 * each step. Providers that omit usage count as zero, so the nudge limit
 * still ends a proactive wait.
 */
export function noteTurnUsage(steps: Steps): void {
  const context = backgroundContext.getStore();
  if (!context) return;

  context.outputTokens = steps.reduce((total, step) => total + (step.usage?.outputTokens ?? 0), 0);
}
