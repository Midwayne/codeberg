const RELOADED_AT = 'codeberg:stale-build-reload';

/** A reload this recent that still fails means the build itself is broken, so the error is left to show. */
const RETRY_AFTER_MS = 10_000;

type StaleBuildPage = {
  target: Pick<EventTarget, 'addEventListener' | 'removeEventListener'>;
  reload: () => void;
  storage: Pick<Storage, 'getItem' | 'setItem'>;
  now?: () => number;
};

/**
 * After an upgrade, a page opened earlier still asks for the previous build's code files,
 * which no longer exist. Reload once onto the new build instead of leaving a broken view.
 */
export function reloadOnStaleBuild({ target, reload, storage, now = Date.now }: StaleBuildPage): () => void {
  const onFailedLoad = () => {
    const last = Number(storage.getItem(RELOADED_AT) ?? 0);
    if (now() - last < RETRY_AFTER_MS) return;

    storage.setItem(RELOADED_AT, String(now()));
    reload();
  };

  target.addEventListener('vite:preloadError', onFailedLoad);

  return () => target.removeEventListener('vite:preloadError', onFailedLoad);
}
