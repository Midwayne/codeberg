import { useEffect, useState } from 'react';

/** Per-browser docs conveniences (chosen tab, checked steps). Storage may be blocked. */
const prefix = 'codeberg.docs.';
const changed = 'codeberg-docs-stored';

export function readStored<T>(key: string, fallback: T): T {
  try {
    const raw = window.localStorage.getItem(prefix + key);

    return raw === null ? fallback : JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

export function writeStored<T>(key: string, value: T) {
  try {
    window.localStorage.setItem(prefix + key, JSON.stringify(value));
  } catch {
    // Blocked storage keeps the choice for this page view only.
  }

  window.dispatchEvent(new CustomEvent(changed, { detail: key }));
}

/** State shared by every block with the same key on the page, restored after hydration. */
export function useStored<T>(key: string, fallback: T): [T, (value: T) => void] {
  const [value, setValue] = useState(fallback);

  useEffect(() => {
    const sync = (event?: Event) => {
      if (!event || (event as CustomEvent<string>).detail === key) setValue(readStored(key, fallback));
    };

    sync();
    window.addEventListener(changed, sync);

    return () => window.removeEventListener(changed, sync);
    // The fallback is a literal at each call site; re-reading on its identity would loop.
  }, [key]);

  function update(next: T) {
    setValue(next);
    writeStored(key, next);
  }

  return [value, update];
}
