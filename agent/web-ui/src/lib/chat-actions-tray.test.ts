import { afterEach, describe, expect, it, vi } from 'vitest';

import { CHAT_ACTIONS_STORAGE_KEY, loadChatActionsOpen, saveChatActionsOpen } from './chat-actions-tray';

function memoryStorage(): Storage {
  const values = new Map<string, string>();

  return {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
  } as Storage;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('chat actions tray choice', () => {
  it('starts shown and remembers a collapse in browser storage', () => {
    const storage = memoryStorage();
    vi.stubGlobal('localStorage', storage);

    expect(loadChatActionsOpen()).toBe(true);

    saveChatActionsOpen(false);
    expect(storage.getItem(CHAT_ACTIONS_STORAGE_KEY)).toBe('collapsed');
    expect(loadChatActionsOpen()).toBe(false);

    saveChatActionsOpen(true);
    expect(loadChatActionsOpen()).toBe(true);
  });

  it('keeps the choice for this page when browser storage is unavailable', () => {
    vi.stubGlobal('localStorage', {
      getItem: () => { throw new Error('blocked'); },
      setItem: () => { throw new Error('blocked'); },
    });

    saveChatActionsOpen(false);
    expect(loadChatActionsOpen()).toBe(false);
  });
});
