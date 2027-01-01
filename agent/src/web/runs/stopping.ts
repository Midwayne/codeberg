import { runId } from './admission.js';
import type { SearchRun } from './types.js';
import { RunError } from './types.js';

export interface StopLookup {
  find(chatId: string, id?: string): Promise<SearchRun | undefined>;
}

/** Coordinates Stop requests across pre-admission, initial publication, and execution. */
export class RunStops {
  private readonly requested = new Set<string>();
  private readonly activeStops = new Map<string, number>();

  check(id: string): void {
    if (this.requested.has(id)) {
      throw new RunError(409, 'This submission was stopped. Send a new prompt to continue.');
    }
  }

  /** Applies any stop recorded before or during initial publication to a newly admitted run. */
  apply(run: SearchRun): void {
    if (this.isStopped(run.record.id)) abortForStop(run);
  }

  async stop(
    runs: StopLookup,
    admission: Promise<unknown> | undefined,
    chatId: string,
    id: string,
    byRequest: boolean,
    pending?: SearchRun,
  ): Promise<void> {
    if (byRequest) {
      id = runId(chatId, id);
      this.requested.add(id);
    }

    const release = this.trackInFlight(id);

    try {
      if (pending?.record.id === id) abortForStop(pending);

      await admission?.catch(() => undefined);

      const run = await runs.find(chatId, id);
      if (!run) {
        if (byRequest) return;

        throw new RunError(404, 'search run not found');
      }

      abortForStop(run);
      await run.done;
    } finally {
      release();
    }
  }

  private isStopped(id: string): boolean {
    return this.requested.has(id) || this.activeStops.has(id);
  }

  private trackInFlight(id: string): () => void {
    this.activeStops.set(id, (this.activeStops.get(id) ?? 0) + 1);

    return () => {
      const remaining = (this.activeStops.get(id) ?? 1) - 1;
      if (remaining > 0) this.activeStops.set(id, remaining);
      else this.activeStops.delete(id);
    };
  }
}

function abortForStop(run: SearchRun): void {
  if (!run.settled && !run.controller.signal.aborted) run.controller.abort('stop');
}
