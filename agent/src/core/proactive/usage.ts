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

  // The previous step's real usage is now counted, so its in-flight figure is done.
  context.stepTokens = 0;

  // A wait opened in that step starts counting from here, so hidden reasoning in it is not charged.
  for (const wait of context.proactiveWaits?.values() ?? []) {
    if (!wait.opening) continue;

    wait.startTokens = context.outputTokens;
    wait.opening = false;
  }
}

/**
 * Output of the step still being generated: a streamed estimate, then its
 * reported usage. A sleep called in that step sees it before `noteTurnUsage`
 * adds the step at the start of the next one.
 */
export function noteStepOutput(tokens: number): void {
  const context = backgroundContext.getStore();
  if (!context) return;

  context.stepTokens = tokens;
}

/** Output tokens this turn, including the step being generated. */
export function turnOutputTokens(context: { outputTokens?: number; stepTokens?: number }): number {
  return (context.outputTokens ?? 0) + (context.stepTokens ?? 0);
}
