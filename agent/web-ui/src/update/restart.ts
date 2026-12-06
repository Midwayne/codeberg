import type { UpdateStatus } from '@agent/core/update/types.js';

type WaitOptions = {
  /** Version running before the restart. */
  from: string;
  load: (signal: AbortSignal) => Promise<UpdateStatus>;
  signal: AbortSignal;
  intervalMs?: number;
  timeoutMs?: number;
};

/**
 * Resolves once the restarted server answers: with a different version, or
 * after it has been unreachable at least once (it went down and came back).
 * Rejects after the timeout so the page can offer a manual reload.
 */
export async function waitForRestart({ from, load, signal, intervalMs = 1000, timeoutMs = 180_000 }: WaitOptions) {
  const deadline = Date.now() + timeoutMs;
  let wentDown = false;

  while (Date.now() < deadline) {
    await sleep(intervalMs, signal);

    try {
      const status = await load(AbortSignal.any([signal, AbortSignal.timeout(intervalMs * 3)]));
      if (wentDown || (status.current && status.current !== from)) return;
    } catch (error) {
      if (signal.aborted) throw error;

      wentDown = true;
    }
  }

  throw new Error('Codeberg did not come back in time.');
}

function sleep(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal.aborted) return reject(signal.reason);

    const timer = setTimeout(resolve, ms);
    signal.addEventListener('abort', () => {
      clearTimeout(timer);
      reject(signal.reason);
    }, { once: true });
  });
}
