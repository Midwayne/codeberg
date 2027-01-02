import { afterEach, describe, expect, it, vi } from 'vitest';

import { PANELS, dragWidth, keyWidth, loadPanelWidth, savePanelWidth } from './panel-width';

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

describe('panel width storage', () => {
  it('starts at the default, remembers a saved width, and clamps a stored one', () => {
    const storage = memoryStorage();
    vi.stubGlobal('localStorage', storage);

    expect(loadPanelWidth('sidebar')).toBe(PANELS.sidebar.initial);

    savePanelWidth('sidebar', 300);
    expect(loadPanelWidth('sidebar')).toBe(300);

    storage.setItem(PANELS.sidebar.key, '5000');
    expect(loadPanelWidth('sidebar')).toBe(PANELS.sidebar.max);

    storage.setItem(PANELS.activity.key, 'wide');
    expect(loadPanelWidth('activity')).toBe(PANELS.activity.initial);
  });

  it('keeps the width for this page when browser storage is unavailable', () => {
    vi.stubGlobal('localStorage', {
      getItem: () => { throw new Error('blocked'); },
      setItem: () => { throw new Error('blocked'); },
    });

    savePanelWidth('source', 700);
    expect(loadPanelWidth('source')).toBe(700);
  });
});

describe('dragWidth', () => {
  it('grows a left sidebar dragged right and a right panel dragged left, within bounds', () => {
    expect(dragWidth('sidebar', 256, 100, 140)).toBe(296);
    expect(dragWidth('activity', 416, 800, 760)).toBe(456);

    expect(dragWidth('sidebar', 256, 100, -500)).toBe(PANELS.sidebar.min);
    expect(dragWidth('activity', 416, 800, 0)).toBe(PANELS.activity.max);
  });
});

describe('keyWidth', () => {
  it('steps with the arrow that points outward, jumps to the ends, and ignores other keys', () => {
    expect(keyWidth('sidebar', 256, 'ArrowRight', false)).toBe(272);
    expect(keyWidth('sidebar', 320, 'ArrowLeft', true)).toBe(256);
    expect(keyWidth('sidebar', 220, 'ArrowLeft', true)).toBe(PANELS.sidebar.min);
    expect(keyWidth('activity', 416, 'ArrowLeft', false)).toBe(432);

    expect(keyWidth('source', 640, 'Home', false)).toBe(PANELS.source.min);
    expect(keyWidth('source', 640, 'End', false)).toBe(PANELS.source.max);
    expect(keyWidth('source', 640, 'Enter', false)).toBeUndefined();
  });
});
