import { backgroundContext } from '../background/context.js';

type Steps = ReadonlyArray<{ usage?: { outputTokens?: number | undefined } }>;

/**
 * Add the output tokens generated since the last step to the turn's running
 * total, before each step. `steps` covers only the current model loop, so a
 * smaller sum means the loop restarted: its steps are all new. Providers that
 * omit usage count as zero, so the nudge limit still ends a proactive wait.
 */
export function noteTurnUsage(steps: Steps): void {
  const context = backgroundContext.getStore();
  if (!context) return;

  const loop = steps.reduce((total, step) => total + (step.usage?.outputTokens ?? 0), 0);
  const seen = context.loopTokens ?? 0;
  const added = loop >= seen ? loop - seen : loop;

  context.outputTokens = (context.outputTokens ?? 0) + added;
  context.loopTokens = loop;
}
