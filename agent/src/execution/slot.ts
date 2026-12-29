interface Lease {
  ok: true;
  signal: AbortSignal;
  release: () => void;
}

type Refusal = { ok: false; code: 'busy' | 'stale_id' | 'closed' };

/** One active generation per pipe. Cancellation still needs time to unwind. */
export class ExecutionSlot {
  private lastId = 0;
  private controller?: AbortController;
  private closed = false;

  start(id: number): Lease | Refusal {
    if (this.closed) return { ok: false, code: 'closed' };
    if (id <= this.lastId) return { ok: false, code: 'stale_id' };
    if (this.controller) return { ok: false, code: 'busy' };

    const controller = new AbortController();
    this.controller = controller;
    this.lastId = id;

    return {
      ok: true,
      signal: controller.signal,
      release: () => {
        if (this.controller === controller) this.controller = undefined;
      },
    };
  }

  cancel(id: number): void {
    if (id === this.lastId) this.controller?.abort();
  }

  close(): void {
    this.closed = true;
    this.controller?.abort();
  }
}
