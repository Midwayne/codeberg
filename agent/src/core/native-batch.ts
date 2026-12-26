import { AsyncLocalStorage } from 'node:async_hooks';
import { onAbort } from './abort.js';

/** One model batch may span several independent tool timeout signals. */
export const lookupScope = new AsyncLocalStorage<object>();

type Call = { name: string; args: Record<string, unknown> };
type Pending = {
  call: Call;
  signal?: AbortSignal;
  resolve: (result: unknown) => void;
  reject: (reason: unknown) => void;
};

function lifetime(group: Pending[]) {
  const signal = group[0]?.signal;
  if (group.every((entry) => entry.signal === signal)) return { signal, cleanup: () => {} };

  const controller = new AbortController();
  let remaining = group.length;
  const remove = group.map((entry) => onAbort(entry.signal, () => {
    entry.reject(entry.signal?.reason);
    if (--remaining === 0) controller.abort(entry.signal?.reason);
  }));

  return { signal: controller.signal, cleanup: () => remove.forEach((off) => off()) };
}

/** Outside an explicit batch, only coalesce calls sharing a cancellation lifetime. */
export class NativeBatch {
  private readonly groups = new Map<object | undefined, Pending[]>();

  constructor(private readonly send: (calls: Call[], signal?: AbortSignal) => Promise<PromiseSettledResult<unknown>[]>) {}

  enqueue(call: Call, signal?: AbortSignal): Promise<unknown> {
    return new Promise((resolve, reject) => {
      const key = lookupScope.getStore() ?? signal;
      const group = this.groups.get(key);
      const entry = { call, signal, resolve, reject };
      if (group && group.length < 8) {
        group.push(entry);

        return;
      }

      const next = [entry];
      this.groups.set(key, next);
      setImmediate(() => {
        if (this.groups.get(key) === next) this.groups.delete(key);
        void this.flush(next);
      });
    });
  }

  private async flush(entries: Pending[]) {
    const group = entries.filter((entry) => {
      if (!entry.signal?.aborted) return true;
      entry.reject(entry.signal.reason);

      return false;
    });
    if (!group.length) return;

    const { signal, cleanup } = lifetime(group);
    try {
      const results = await this.send(group.map((entry) => entry.call), signal);
      if (results.length !== group.length) throw new Error('Incomplete daemon batch response');

      results.forEach((result, i) => {
        if (result.status === 'fulfilled') group[i]!.resolve(result.value);
        else group[i]!.reject(result.reason);
      });
    } catch (error) {
      for (const entry of group) entry.reject(error);
    } finally {
      cleanup();
    }
  }
}
