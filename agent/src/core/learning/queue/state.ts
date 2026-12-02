import { DEFAULT_LEASE_MS } from './policy.js';

/** One chain per queue folder, shared by every queue object in this process. */
const chains = new Map<string, Promise<unknown>>();

export class DurableJobQueueState {
  constructor(
    readonly root: string,
    readonly now: () => Date = () => new Date(),
    readonly leaseMs = DEFAULT_LEASE_MS,
  ) {}

  /**
   * Run one queue change at a time within this process, so a "run again"
   * request from this process can never land between a claim's rename and its
   * rewrite of the job file and be lost. Another process sharing the queue
   * folder, such as codeberg-ask, is not covered.
   */
  exclusive<T>(change: () => Promise<T>): Promise<T> {
    const next = (chains.get(this.root) ?? Promise.resolve()).then(change);
    chains.set(
      this.root,
      next.catch(() => undefined),
    );

    return next;
  }
}
