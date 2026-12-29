import { probe, request, useFallback } from './collector.js';
import { start } from './lifecycle.js';
import type { ResourceMonitorClientState } from './state.js';
import { DISK_MS, RETENTION_MS, SAMPLE_MS } from './types.js';

export async function read(state: ResourceMonitorClientState, after = 0): Promise<string> {
  if (!state.started) start(state);

  // Retry once if the connection failed during a successful handoff.
  for (let attempt = 0; attempt < 2 && state.registration; attempt++) {
    const { registration } = state;

    try {
      const url = new URL('/resources', state.endpoint);
      if (after) url.searchParams.set('after', String(after));

      const response = await request(state, url);
      if (!response.ok) throw new Error(`resource daemon returned ${response.status}`);

      const pid = response.headers.get('X-Codeberg-Pid');
      if (registration === state.registration && pid !== registration.pid) void probe(state);

      return await response.text(); // Relay bytes without parsing/re-encoding history.
    } catch {
      if (registration === state.registration) useFallback(state);
    }
  }

  const current = state.history.at(-1) ?? null;
  if (current && after > current.timestamp) after = 0;

  return JSON.stringify({
    current,
    history: state.history
      .filter((row) => row.timestamp > after)
      .map((row) => ({ ...row, processes: [] })),
    retentionMs: RETENTION_MS,
    sampleIntervalMs: SAMPLE_MS,
    diskIntervalMs: DISK_MS,
    collector: 'worker',
    collectorId: state.workerId,
  });
}

export function invalidateDisk(state: ResourceMonitorClientState): void {
  if (state.registration) {
    void request(state, new URL('/resources/refresh', state.endpoint), { method: 'POST' }).catch(
      () => undefined,
    );
  } else state.worker?.postMessage({ kind: 'refreshDisk' });
}
