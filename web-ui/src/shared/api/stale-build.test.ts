import { expect, it, vi } from 'vitest';

import { reloadOnStaleBuild } from './stale-build';

function page() {
  const target = new EventTarget();
  const reload = vi.fn();
  const stored = new Map<string, string>();
  const storage = { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => void stored.set(key, value) };

  return { target, reload, storage };
}

it('reloads onto the new build once when a code file of the old one is gone, then lets a repeat failure show', () => {
  const { target, reload, storage } = page();
  let now = 1_000_000;
  reloadOnStaleBuild({ target, reload, storage, now: () => now });

  target.dispatchEvent(new Event('vite:preloadError'));
  expect(reload).toHaveBeenCalledOnce();

  // Still failing right after that reload: the build itself is broken, so do not loop.
  now += 2_000;
  target.dispatchEvent(new Event('vite:preloadError'));
  expect(reload).toHaveBeenCalledOnce();

  // A later upgrade gets its own reload.
  now += 60_000;
  target.dispatchEvent(new Event('vite:preloadError'));
  expect(reload).toHaveBeenCalledTimes(2);
});
