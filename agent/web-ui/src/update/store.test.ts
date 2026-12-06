import { afterEach, expect, it, vi } from 'vitest';
import type { UpdateStatus } from '@agent/core/update/types.js';
import { UpdateStore } from './store';
import { waitForRestart } from './restart';

const ready: UpdateStatus = { state: 'ready', current: 'v2.0.1', latest: 'v2.1.0', automatic: true };

let store: UpdateStore | undefined;

afterEach(() => store?.dispose());

it('restarts into the version shown, waits for the new server, then reloads the page', async () => {
  const reload = vi.fn();
  const wait = vi.fn(async () => undefined);
  const restart = vi.fn(async () => ready);
  store = new UpdateStore({ load: async () => ready, restart, wait, reload });
  const unsubscribe = store.subscribe(() => undefined);
  await vi.waitFor(() => expect(store!.getSnapshot().status).toEqual(ready));

  await store.restart();

  expect(restart).toHaveBeenCalledWith('v2.1.0');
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

it('keeps a refused restart\'s reason while polling shows the newer update', async () => {
  const newer = { ...ready, latest: 'v2.2.0' };
  const load = vi.fn<() => Promise<UpdateStatus>>().mockResolvedValueOnce(ready).mockResolvedValue(newer);
  const refusal = 'A different update is ready. Check it, then restart.';
  store = new UpdateStore({ load, restart: async () => { throw new Error(refusal); } });
  const unsubscribe = store.subscribe(() => undefined);
  await vi.waitFor(() => expect(store!.getSnapshot().status).toEqual(ready));

  await store.restart();
  await vi.waitFor(() => expect(store!.getSnapshot().status).toEqual(newer));

  expect(store.getSnapshot().error).toBe(refusal);
  unsubscribe();
});

it('clears a failed check once the launcher answers again', async () => {
  const load = vi.fn<() => Promise<UpdateStatus>>().mockResolvedValue(ready);
  store = new UpdateStore({ load, check: async () => { throw new Error('Update service unavailable.'); } });
  const unsubscribe = store.subscribe(() => undefined);
  await vi.waitFor(() => expect(store!.getSnapshot().status).toEqual(ready));

  await store.check();
  expect(store.getSnapshot().error).toBe('Update service unavailable.');

  // The next poll, which normally comes minutes later.
  (store as unknown as { poll: { wake(): void } }).poll.wake();
  await vi.waitFor(() => expect(store!.getSnapshot().error).toBe(''));
  unsubscribe();
});

it('offers a manual reload when the server does not come back', async () => {
  store = new UpdateStore({ restart: async () => ready, wait: async () => { throw new Error('timed out'); } });

  await store.restart();

  expect(store.getSnapshot().restart).toBe('stalled');
});

it('waits for a new version, even when the old server answers again after going quiet', async () => {
  const signal = new AbortController().signal;
  const upgraded = { ...ready, state: 'current' as const, current: 'v2.1.0' };
  const slowShutdown = vi.fn<(signal: AbortSignal) => Promise<UpdateStatus>>()
    .mockRejectedValueOnce(new Error('timed out'))
    .mockResolvedValueOnce(ready)
    .mockResolvedValueOnce(upgraded);

  await waitForRestart({ from: 'v2.0.1', load: slowShutdown, signal, intervalMs: 1 });
  expect(slowShutdown).toHaveBeenCalledTimes(3);

  const unchanged = async () => ready;
  await expect(waitForRestart({ from: 'v2.0.1', load: unchanged, signal, intervalMs: 1, timeoutMs: 20 })).rejects.toThrow();
});

it('settles for the server going down and returning when the old version is unknown', async () => {
  const signal = new AbortController().signal;
  const bounce = vi.fn<(signal: AbortSignal) => Promise<UpdateStatus>>()
    .mockResolvedValueOnce(ready)
    .mockRejectedValueOnce(new Error('connection refused'))
    .mockResolvedValueOnce(ready);

  await waitForRestart({ from: '', load: bounce, signal, intervalMs: 1 });
  expect(bounce).toHaveBeenCalledTimes(3);
});
