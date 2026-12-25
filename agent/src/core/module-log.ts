import { AsyncLocalStorage } from 'node:async_hooks';
import { join } from 'node:path';

import { redactSecrets } from './learning/redact.js';
import { appendLogLine } from './log-writer.js';

const projectLog = new AsyncLocalStorage<string>();

export function moduleLogDirectory(): string {
  return projectLog.getStore() ?? process.env.CODEBERG_LOG_DIR ?? '';
}

export function withProjectLog<T>(dir: string, action: () => T): T {
  return projectLog.run(dir, action);
}

type Module = 'agent' | 'learning-agent';

/** Lifecycle and error metadata only: prompts, answers, and tool payloads stay out of logs. */
export function writeModuleLog(
  module: Module,
  event: string,
  fields: Record<string, string | number | boolean> = {},
  dir = projectLog.getStore() ?? process.env.CODEBERG_LOG_DIR,
): void {
  if (!dir) return;

  appendLogLine(
    join(dir, `${module}.log`),
    JSON.stringify({ timestamp: new Date().toISOString(), event, ...fields }) + '\n',
  );
}

/** Local diagnostic trace: unlike lifecycle logs this includes redacted model input and output. */
export function writeLearningTrace(
  event: string,
  fields: Record<string, unknown> = {},
  dir = projectLog.getStore() ?? process.env.CODEBERG_LOG_DIR,
): void {
  if (!dir) return;

  try {
    const safeFields = Object.fromEntries(
      Object.entries(fields).map(([key, value]) => {
        if ((key === 'prompt' || key === 'raw') && typeof value === 'string') {
          try {
            // Redact decoded JSON values, then re-encode so secrets never corrupt the trace syntax.
            return [key, JSON.stringify(redactSecrets(JSON.parse(value)))];
          } catch {
            /* A non-JSON response is still useful as redacted text. */
          }
        }

        return [key, redactSecrets(value)];
      }),
    );

    appendLogLine(
      join(dir, 'learning-agent-trace.log'),
      JSON.stringify({ timestamp: new Date().toISOString(), event, ...safeFields }) + '\n',
    );
  } catch (error) {
    console.error('cannot write learning-agent trace:', error);
  }
}
