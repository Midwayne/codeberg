import { afterEach, expect, it, vi } from 'vitest';

import { measureMarkers } from './rail-geometry';

afterEach(() => vi.unstubAllGlobals());

class Row {
  constructor(private id: string, private top: number) {}

  getAttribute(name: string) {
    return name === 'data-message-id' ? this.id : null;
  }

  getBoundingClientRect() {
    return { top: this.top };
  }
}

it('measures the first matching row for each prompt in one scan and falls back for absent rows', () => {
  vi.stubGlobal('HTMLElement', Row);
  const rows = [new Row('a"', 45), new Row('a"', 65), new Row('reply', 80), new Row('q', 105)];
  const querySelectorAll = vi.fn(() => rows);
  const root = {
    querySelectorAll,
    getBoundingClientRect: () => ({ top: 20 }),
    scrollHeight: 200,
    scrollTop: 15,
  } as unknown as HTMLElement;
  const users = ['a"', 'missing', 'q'].map((id) => ({ id, prompt: '' }));

  expect(measureMarkers(root, users)).toEqual([
    { id: 'a"', topInContent: 40, fraction: 0.2 },
    { id: 'missing', topInContent: 0, fraction: 0.5 },
    { id: 'q', topInContent: 100, fraction: 0.5 },
  ]);
  expect(querySelectorAll).toHaveBeenCalledTimes(1);
  expect(querySelectorAll).toHaveBeenCalledWith('[data-message-id]');
});
