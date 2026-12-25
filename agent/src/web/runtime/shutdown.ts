import { closeBrowserSessions } from '../../core/browser/sessions.js';
import { type Server } from 'node:http';
import { flushLogs } from '../../core/log-writer.js';
import { writeModuleLog } from '../../core/module-log.js';
import type { OwnedRuntime } from './types.js';
import { conflict } from '../../core/http-error.js';

function stopRuntimes(owned: OwnedRuntime[]): void {
  for (const runtime of owned) {
    void runtime.runs?.close();
    runtime.learning?.stop();
    runtime.resources.stop();
  }
}

/** Exit codes for a shutdown the server handled itself, one per signal. */
const EXIT_CODES = { SIGHUP: 129, SIGINT: 130, SIGTERM: 143 } as const;

type ShutdownSignal = keyof typeof EXIT_CODES;

/** A shutdown that hangs exits anyway after this, within the launcher's grace. */
export const SHUTDOWN_LIMIT_MS = 10_000;

export function installShutdown(server: Server, owned: OwnedRuntime[], env: NodeJS.ProcessEnv = process.env): void {
  let shuttingDown = false;
  const shutdown = async (signal: ShutdownSignal) => {
    // A second Ctrl-C quits now. A repeated SIGTERM or SIGHUP is the same
    // request again (the launcher forwards one that may also reach us
    // directly), so the shutdown in progress keeps going, up to its limit.
    if (shuttingDown) {
      if (signal === 'SIGINT') process.exit(EXIT_CODES.SIGINT);

      return;
    }

    shuttingDown = true;
    const limit = setTimeout(() => process.exit(EXIT_CODES[signal]), SHUTDOWN_LIMIT_MS).unref();

    // The durable queue recovers interrupted work on the next launch.
    stopRuntimes(owned);
    writeModuleLog('agent', 'stopping', { signal });
    writeModuleLog('learning-agent', 'stopping', { signal });
    await closeBrowserSessions();
    await new Promise<void>((resolve) => server.close(() => resolve()));
    await Promise.all(owned.map(async (runtime) => {
      await runtime.runs?.close();
      await runtime.pool.close();
    }));

    await flushLogs();
    clearTimeout(limit);
    process.exit(EXIT_CODES[signal]);
  };

  process.on('SIGINT', () => void shutdown('SIGINT'));
  process.on('SIGTERM', () => void shutdown('SIGTERM'));

  // A closing terminal shuts down cleanly, unless Codeberg runs under nohup.
  // Node resets an inherited ignore at startup, so nohup needs a handler too.
  if (env.CODEBERG_HANGUP_IGNORED === '1') process.on('SIGHUP', () => undefined);
  else process.on('SIGHUP', () => void shutdown('SIGHUP'));

  process.once('beforeExit', () => {
    stopRuntimes(owned);
    for (const runtime of owned) void runtime.pool.close();
  });
}

export async function disposeProjectRuntime(owned: OwnedRuntime[], id: string): Promise<void> {
  const runtimes = owned.filter((runtime) => runtime.projectId === id);
  if (runtimes.some((runtime) => runtime.learning?.busy || runtime.resources.busy || runtime.runs?.busy))
    throw conflict('Project is busy. Try again after background jobs finish.');

  stopRuntimes(runtimes);
  await Promise.all(runtimes.map(async (runtime) => {
    await runtime.runs?.close();
    await runtime.pool.close();
  }));
  for (const runtime of runtimes) owned.splice(owned.indexOf(runtime), 1);
}
