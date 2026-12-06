import { afterEach, expect, it, vi } from 'vitest';
import type { UpdateStatus } from '@agent/core/update/types.js';
import { UpdateStore } from './store';
import { waitForRestart } from './restart';

const ready: UpdateStatus = { state: 'ready', current: 'v2.0.1', latest: 'v2.1.0', automatic: true };

let store: UpdateStore | undefined;

afterEach(() => store?.dispose());

it('restarts, waits for the new server, then reloads the page', async () => {
  const reload = vi.fn();
  const wait = vi.fn(async () => undefined);
  store = new UpdateStore({ load: async () => ready, restart: async () => ready, wait, reload });
  const unsubscribe = store.subscribe(() => undefined);
  await vi.waitFor(() => expect(store!.getSnapshot().status).toEqual(ready));

  await store.restart();

  expect(wait).toHaveBeenCalledWith(expect.objectContaining({ from: 'v2.0.1' }));
  expect(reload).toHaveBeenCalledOnce();
  unsubscribe();
});

it('keeps the page and reports why when the launcher refuses the restart', async () => {
  const reload = vi.fn();
  store = new UpdateStore({ restart: async () => { throw new Error('No update is ready yet.'); }, reload });

  await store.restart();

  expect(store.getSnapshot()).toMatchObject({ restart: 'idle', error: 'No update is ready yet.' });
  expect(reload).not.toHaveBeenCalled();
});

it('offers a manual reload when the server does not come back', async () => {
  store = new UpdateStore({ restart: async () => ready, wait: async () => { throw new Error('timed out'); } });

  await store.restart();

  expect(store.getSnapshot().restart).toBe('stalled');
});

it('waits for the server to go down and return, or to report a new version', async () => {
  const signal = new AbortController().signal;
  const bounce = vi.fn<(signal: AbortSignal) => Promise<UpdateStatus>>()
    .mockResolvedValueOnce(ready)
    .mockRejectedValueOnce(new Error('connection refused'))
    .mockResolvedValueOnce(ready);

  await waitForRestart({ from: 'v2.0.1', load: bounce, signal, intervalMs: 1 });
  expect(bounce).toHaveBeenCalledTimes(3);

  const upgraded = async () => ({ ...ready, state: 'current' as const, current: 'v2.1.0' });
  await expect(waitForRestart({ from: 'v2.0.1', load: upgraded, signal, intervalMs: 1 })).resolves.toBeUndefined();

  const unchanged = async () => ready;
  await expect(waitForRestart({ from: 'v2.0.1', load: unchanged, signal, intervalMs: 1, timeoutMs: 20 })).rejects.toThrow();
});
