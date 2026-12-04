import { describe, expect, it } from 'vitest';

import { PinSync } from './pin-sync';

describe('PinSync', () => {
  it('rolls back only the pin whose save failed when saves overlap', () => {
    const sync = new PinSync();

    const a = sync.begin('a');
    const b = sync.begin('b');
    expect(sync.ids).toEqual(['a', 'b']);

    sync.failed(a);
    expect(sync.ids).toEqual(['b']);

    sync.succeeded(['b']);
    expect(sync.ids).toEqual(['b']);
    expect(b.pinned).toBe(true);
  });

  it('keeps later optimistic pins when an earlier save answers first', () => {
    const sync = new PinSync();

    sync.begin('a');
    const b = sync.begin('b');

    // The server has only seen `a` so far; `b` must not disappear.
    sync.succeeded(['a']);
    expect(sync.ids).toEqual(['a', 'b']);

    sync.failed(b);
    expect(sync.ids).toEqual(['a']);
  });

  it('takes the server list once no save is pending', () => {
    const sync = new PinSync();
    sync.loaded(['x']);

    sync.begin('a');
    sync.succeeded(['x', 'a', 'from-another-tab']);

    expect(sync.ids).toEqual(['x', 'a', 'from-another-tab']);
  });

  it('ignores a slow initial load that lands after the user has toggled', () => {
    const sync = new PinSync();

    sync.begin('a');
    sync.succeeded(['a']);

    expect(sync.loaded([])).toBe(false);
    expect(sync.ids).toEqual(['a']);
  });

  it('rolls an unpin back to pinned', () => {
    const sync = new PinSync();
    sync.loaded(['a']);

    const unpin = sync.begin('a');
    expect(unpin.pinned).toBe(false);
    expect(sync.ids).toEqual([]);

    sync.failed(unpin);
    expect(sync.ids).toEqual(['a']);
  });

  it('sends one save at a time, so the server applies pins in the order they were clicked', async () => {
    const sync = new PinSync();
    const order: string[] = [];
    let releaseFirst = () => undefined as void;

    const first = sync.enqueue(() => new Promise<void>((resolve) => {
      order.push('pin start');
      releaseFirst = () => { order.push('pin end'); resolve(); };
    }));
    const second = sync.enqueue(async () => { order.push('unpin start'); });

    await Promise.resolve();
    expect(order).toEqual(['pin start']);

    releaseFirst();
    await Promise.all([first, second]);
    expect(order).toEqual(['pin start', 'pin end', 'unpin start']);
  });

  it('keeps the queue going after a save fails', async () => {
    const sync = new PinSync();

    await expect(sync.enqueue(async () => { throw new Error('offline'); })).rejects.toThrow('offline');
    await expect(sync.enqueue(async () => 'saved')).resolves.toBe('saved');
  });
});
