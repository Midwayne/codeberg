import type { UpdateStatus } from '@agent/core/update/types.js';
import { startPoll, type Poll } from '../lib/poll';
import { checkForUpdate, loadUpdate, requestRestart } from './api';
import { waitForRestart } from './restart';

/** `waiting` covers the launcher stopping and starting again; `stalled` offers a manual reload. */
export type RestartPhase = 'idle' | 'requesting' | 'waiting' | 'stalled';

export type UpdateSnapshot = {
  status?: UpdateStatus;
  error: string;
  checking: boolean;
  restart: RestartPhase;
};

type UpdateDependencies = {
  load: typeof loadUpdate;
  check: typeof checkForUpdate;
  restart: typeof requestRestart;
  wait: typeof waitForRestart;
  reload: () => void;
};

/** Poll quickly while the launcher works, rarely otherwise; it checks releases itself. */
const ACTIVE_MS = 1000;
const IDLE_MS = 5 * 60_000;
const RETRY_MS = 30_000;

const defaults: UpdateDependencies = {
  load: loadUpdate,
  check: checkForUpdate,
  restart: requestRestart,
  wait: waitForRestart,
  reload: () => location.reload(),
};

/** One shared view of the launcher's update state for every component that shows it. */
export class UpdateStore {
  private snapshot: UpdateSnapshot = { error: '', checking: false, restart: 'idle' };
  private readonly listeners = new Set<() => void>();
  private readonly deps: UpdateDependencies;
  private poll?: Poll;
  private stopRestart = new AbortController();
  /** A refused restart's reason outlasts polls; every other error clears on the next status. */
  private keepError = false;

  constructor(deps: Partial<UpdateDependencies> = {}) {
    this.deps = { ...defaults, ...deps };
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    if (this.listeners.size === 1) this.startPolling();

    return () => {
      this.listeners.delete(listener);
      if (this.listeners.size > 0) return;

      this.poll?.stop();
      this.poll = undefined;
    };
  };

  getSnapshot = () => this.snapshot;

  check = async () => {
    if (this.snapshot.checking) return;

    this.set({ checking: true, error: '' });
    try {
      this.set({ status: await this.deps.check() });
      this.poll?.wake();
    } catch (error) {
      this.set({ error: message(error, 'Could not check for updates.') });
    } finally {
      this.set({ checking: false });
    }
  };

  restart = async () => {
    if (this.snapshot.restart === 'requesting' || this.snapshot.restart === 'waiting') return;

    const from = this.snapshot.status?.current ?? '';
    this.set({ restart: 'requesting', error: '' });
    try {
      await this.deps.restart(this.snapshot.status?.latest);
    } catch (error) {
      // A refusal may mean a newer update replaced this one; show the current state.
      this.set({ restart: 'idle', error: message(error, 'Could not restart Codeberg.') });
      this.keepError = true;
      this.poll?.wake();

      return;
    }

    // The server is going away; background polling would only report failures.
    this.poll?.stop();
    this.set({ restart: 'waiting' });
    try {
      await this.deps.wait({ from, load: this.deps.load, signal: this.stopRestart.signal });
      this.deps.reload();
    } catch {
      if (!this.stopRestart.signal.aborted) this.set({ restart: 'stalled' });
    }
  };

  /** Stops polling and any restart wait (tests and hot reload). */
  dispose() {
    this.stopRestart.abort();
    this.stopRestart = new AbortController();
    this.poll?.stop();
    this.poll = undefined;
  }

  private startPolling() {
    this.poll = startPoll({
      load: (signal) => this.deps.load(signal),
      done: (status) => {
        this.set(this.keepError ? { status } : { status, error: '' });

        return working(status) ? ACTIVE_MS : IDLE_MS;
      },
      fail: (error) => {
        this.set({ error: message(error, 'Update status unavailable.') });

        return RETRY_MS;
      },
      timeoutMs: 10_000,
    });
  }

  private set(change: Partial<UpdateSnapshot>) {
    if (change.error !== undefined) this.keepError = false;

    this.snapshot = { ...this.snapshot, ...change };
    for (const listener of this.listeners) listener();
  }
}

/** Whether the launcher is checking or downloading, including behind a ready update. */
function working(status: UpdateStatus): boolean {
  return status.state === 'checking' || status.state === 'downloading' || Boolean(status.checking || status.next);
}

function message(error: unknown, fallback: string): string {
  return error instanceof Error && error.message ? error.message : fallback;
}

export const updateStore = new UpdateStore();
