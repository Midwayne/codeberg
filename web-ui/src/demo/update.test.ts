import { expect, it } from 'vitest';
import type { UpdateStatus } from '@/features/update/types';
import { waitForRestart } from '@/features/update/restart';
import { setDemoUpdate, updateDemoResponse } from './update';

async function load(): Promise<UpdateStatus> {
  const response = updateDemoResponse(new URL('http://demo/api/update'))!;
  if (!response.ok) throw new Error(`HTTP ${response.status}`);

  return await response.json() as UpdateStatus;
}

it('comes back from a demo restart on the version it was ready to start', async () => {
  setDemoUpdate('ready');
  const restart = updateDemoResponse(new URL('http://demo/api/update/restart'), { method: 'POST' })!;
  expect(restart.status).toBe(202);

  const signal = new AbortController().signal;
  await waitForRestart({ from: 'v9.8.0', load, signal, intervalMs: 1, timeoutMs: 200 });
});
