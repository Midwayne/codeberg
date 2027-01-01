interface Lease {
  ok: true;
  signal: AbortSignal;
  release: () => void;
}

type Refusal = { ok: false; code: 'busy' | 'stale_id' | 'closed' };

/**
 * Tracks bounded concurrent execution slots on one stdio pipe.
 * Monotonic turn IDs ensure delayed cancellations never reach another turn.
 */
export class ExecutionSlot {
  private readonly maxConcurrent: number;
  private readonly active = new Map<number, AbortController>();
  private lastId = 0;
  private closed = false;

  constructor(maxConcurrent = 1) {
    this.maxConcurrent = Math.max(1, Math.floor(maxConcurrent));
  }

  get activeCount(): number {
    return this.active.size;
  }

  start(id: number): Lease | Refusal {
    if (this.closed) return { ok: false, code: 'closed' };
    if (id <= this.lastId) return { ok: false, code: 'stale_id' };
    if (this.active.size >= this.maxConcurrent) return { ok: false, code: 'busy' };

    const controller = new AbortController();
    this.active.set(id, controller);
    this.lastId = id;

    return {
      ok: true,
      signal: controller.signal,
      release: () => {
        if (this.active.get(id) === controller) {
          this.active.delete(id);
        }
      },
    };
  }

  cancel(id: number): void {
    this.active.get(id)?.abort();
  }

  /** Stop admitting new turns while allowing active turns to drain cleanly. */
  beginShutdown(): void {
    this.closed = true;
  }

  /** Stop admitting new turns and abort every active turn immediately. */
  close(): void {
    this.closed = true;

    for (const controller of this.active.values()) {
      controller.abort();
    }
  }
}
