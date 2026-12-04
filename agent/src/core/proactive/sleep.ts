import type { ToolExecutionOptions, ToolSet } from 'ai';

import { backgroundContext, type BackgroundContext, type ProactiveWait } from '../background/context.js';
import type { SleepInput } from '../background/sleep.js';
import type { ProactiveConfig } from './config.js';
import { turnOutputTokens } from './usage.js';

type Execute = (input: SleepInput, options: ToolExecutionOptions<unknown>) => Promise<unknown>;

/** Declined sleeps per wait. Past this the agent may sleep even with budget left. */
export const MAX_NUDGES = 3;

const UNFINISHED = new Set(['running', 'cancelling']);

const NUDGES = [
  'Keep working while it runs.',
  'Use the time: look at the code again, or plan and prepare your next step.',
  'Think through the likely results, success and each plausible failure, and what you will do for each.',
  'Review your findings so far for mistakes, or check what the next step will need.',
];

/**
 * Proactive compute while background work runs. A sleep on jobs that are
 * still running is declined with a nudge until the agent has generated the
 * per-wait budget after the step that first asked, so it keeps reasoning and exploring
 * instead of idling. Then it sleeps as usual. Without a config the tools are
 * returned as is.
 */
export function withProactiveSleep(tools: ToolSet, config: ProactiveConfig | undefined): ToolSet {
  const sleep = tools.sleep_agent;
  const execute = sleep?.execute as Execute | undefined;
  if (!config || !sleep || !execute) return tools;

  const proactive: Execute = async (input, options) => {
    const context = backgroundContext.getStore();
    const ids = input.job_ids ?? [];
    if (!context || ids.length === 0) return execute.call(sleep, input, options);

    const running = await runningJobs(context, ids);
    if (running === undefined) return execute.call(sleep, input, options);

    if (running.length === 0) return finished();

    const wait = waitFor(context, ids);
    const spent = wait.opening ? 0 : turnOutputTokens(context) - wait.startTokens;
    const left = config.maxOutputTokens - spent;
    if (left <= 0 || wait.nudges >= MAX_NUDGES) return execute.call(sleep, input, options);

    wait.nudges++;

    return keepWorking(running, left, wait.nudges);
  };

  return { ...tools, sleep_agent: { ...sleep, execute: proactive } as ToolSet[string] };
}

/** IDs of the listed jobs that still run; undefined when one cannot be read, so sleep reports it. */
async function runningJobs(context: BackgroundContext, ids: readonly string[]): Promise<string[] | undefined> {
  try {
    const jobs = await Promise.all(ids.map((id) => context.jobs.get(context.chatId, id)));

    return jobs.filter((job) => UNFINISHED.has(job.status)).map((job) => job.id);
  } catch {
    return undefined;
  }
}

function waitFor(context: BackgroundContext, ids: readonly string[]): ProactiveWait {
  const key = [...ids].sort().join('\n');
  context.proactiveWaits ??= new Map();

  const existing = context.proactiveWaits.get(key);
  if (existing) return existing;

  const wait = { startTokens: context.outputTokens ?? 0, nudges: 0, opening: true };
  context.proactiveWaits.set(key, wait);

  return wait;
}

function keepWorking(running: readonly string[], tokensLeft: number, nudge: number) {
  const jobs = running.join(', ');

  return {
    sleeping: false,
    proactive: `Not sleeping yet: job ${jobs} is still running. ${NUDGES[(nudge - 1) % NUDGES.length]} ` +
      'Normal tool permissions apply. Call sleep_agent again when you have nothing useful left to do.',
    proactive_tokens_left: tokensLeft,
  };
}

function finished() {
  return {
    sleeping: false,
    proactive: 'Every listed job has already finished. Read the results with background_tool_status instead of sleeping.',
  };
}
