import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import type { UpdateStatus } from '@agent/core/update/types.js';
import { UpdateButtonView } from './update-button';
import { UpdatesPanelView } from './updates-panel';
import type { UpdateSnapshot } from './store';

const base: UpdateStatus = { state: 'current', current: 'v2.0.1', latest: 'v2.0.1', automatic: true };

function props(status: Partial<UpdateStatus>, snapshot: Partial<UpdateSnapshot> = {}) {
  return {
    snapshot: { status: { ...base, ...status }, error: '', checking: false, restart: 'idle' as const, ...snapshot },
    check: async () => undefined,
    restart: async () => undefined,
  };
}

it('shows the header indicator only when there is something to do', () => {
  expect(renderToStaticMarkup(<UpdateButtonView {...props({})} />)).toBe('');
  expect(renderToStaticMarkup(<UpdateButtonView {...props({ state: 'downloading', latest: 'v2.1.0' })} />)).toBe('');

  expect(renderToStaticMarkup(<UpdateButtonView {...props({ state: 'ready', latest: 'v2.1.0' })} />))
    .toContain('aria-label="Restart to update to v2.1.0"');
  expect(renderToStaticMarkup(<UpdateButtonView {...props({ state: 'available', latest: 'v2.1.0', automatic: false })} />))
    .toContain('aria-label="Update available: v2.1.0"');
});

it('covers the page while restarting, with a reload once it stalls', () => {
  const waiting = renderToStaticMarkup(<UpdateButtonView {...props({ state: 'ready', latest: 'v2.1.0' }, { restart: 'waiting' })} />);
  const stalled = renderToStaticMarkup(<UpdateButtonView {...props({ state: 'ready', latest: 'v2.1.0' }, { restart: 'stalled' })} />);

  expect(waiting).toContain('aria-label="Restarting Codeberg"');
  expect(waiting).not.toContain('Reload page');
  expect(stalled).toContain('Reload page');
});

it('offers Restart now only for a downloaded update and checks only when idle', () => {
  const ready = renderToStaticMarkup(<UpdatesPanelView {...props({ state: 'ready', latest: 'v2.1.0' })} />);
  const current = renderToStaticMarkup(<UpdatesPanelView {...props({})} />);
  const checking = renderToStaticMarkup(<UpdatesPanelView {...props({}, { checking: true })} />);

  expect(ready).toContain('Restart now');
  expect(ready).not.toContain('Check for updates');
  expect(current).toContain('Check for updates');
  expect(current).not.toContain('Restart now');
  expect(checking).toMatch(/disabled=""[^>]*>Checking…/);
});

it('shows download progress and the manual command where they apply', () => {
  const downloading = renderToStaticMarkup(<UpdatesPanelView {...props({ state: 'downloading', latest: 'v2.1.0', progress: 0.426 })} />);
  const manual = renderToStaticMarkup(<UpdatesPanelView {...props({ state: 'available', latest: 'v2.1.0', automatic: false,
    command: 'git pull && ./launcher/update.sh' })} />);

  expect(downloading).toMatch(/role="progressbar"[^>]*aria-valuenow="43"/);
  expect(manual).toContain('git pull &amp;&amp; ./launcher/update.sh');
  expect(manual).not.toContain('role="progressbar"');
});
