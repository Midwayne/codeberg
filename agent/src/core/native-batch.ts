type Call = { name: string; args: Record<string, unknown> };
type Pending = {
  call: Call;
  resolve: (result: unknown) => void;
  reject: (reason: unknown) => void;
};

/** Only group lookups with the same cancellation lifetime, within one event loop turn. */
export class NativeBatch {
  private readonly groups = new Map<AbortSignal | undefined, Pending[]>();

  constructor(private readonly send: (calls: Call[], signal?: AbortSignal) => Promise<PromiseSettledResult<unknown>[]>) {}

  enqueue(call: Call, signal?: AbortSignal): Promise<unknown> {
    return new Promise((resolve, reject) => {
      const group = this.groups.get(signal);
      const entry = { call, resolve, reject };
      if (group && group.length < 8) {
        group.push(entry);

        return;
      }

      const next = [entry];
      this.groups.set(signal, next);
      setImmediate(() => {
        if (this.groups.get(signal) === next) this.groups.delete(signal);
        void this.flush(next, signal);
      });
    });
  }

  private async flush(group: Pending[], signal?: AbortSignal) {
    try {
      signal?.throwIfAborted();
      const results = await this.send(group.map((entry) => entry.call), signal);
      if (results.length !== group.length) throw new Error('Incomplete daemon batch response');

      results.forEach((result, i) => {
        if (result.status === 'fulfilled') group[i].resolve(result.value);
        else group[i].reject(result.reason);
      });
    } catch (error) {
      for (const entry of group) entry.reject(error);
    }
  }
}
