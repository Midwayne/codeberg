import { useSyncExternalStore } from 'react';
import { updateStore, type UpdateStore } from './store';

/** The launcher's update state, shared by the header and Settings. */
export function useUpdate(store: UpdateStore = updateStore) {
  const snapshot = useSyncExternalStore(store.subscribe, store.getSnapshot, store.getSnapshot);

  return { snapshot, check: store.check, restart: store.restart };
}

export type UseUpdate = ReturnType<typeof useUpdate>;
