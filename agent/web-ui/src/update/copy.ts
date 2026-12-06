import type { UpdateStatus } from '@agent/core/update/types.js';
import { timeAgo } from '../lib/utils';

export type UpdateTone = 'busy' | 'ok' | 'action' | 'error' | 'muted';

/** How to apply an update this installation cannot apply itself. */
export const MANUAL_STEPS = 'Stop Codeberg, run this, then start it again.';

export type UpdateCopy = { title: string; detail: string; tone: UpdateTone };

/** What the Updates panel says for each launcher state. */
export function describeUpdate(status: UpdateStatus | undefined, installed: string): UpdateCopy {
  if (!status) return { title: 'Checking for updates…', detail: '', tone: 'busy' };

  const latest = status.latest ?? 'A new version';
  const current = status.current || installed;

  switch (status.state) {
    case 'unsupported':
      return { title: 'Updates are off', detail: status.message ?? 'Development builds don’t update in the app.', tone: 'muted' };
    case 'idle':
      return { title: 'Not checked yet', detail: '', tone: 'muted' };
    case 'checking':
      return { title: 'Checking for updates…', detail: '', tone: 'busy' };
    case 'current':
      return { title: `${current} is the latest version`, detail: checked(status.checkedAt), tone: 'ok' };
    case 'downloading':
      return { title: `Downloading ${latest}…`, detail: '', tone: 'busy' };
    case 'ready':
      return { title: `${latest} is ready`, detail: readyDetail(status), tone: 'action' };
    case 'available':
      return { title: `${latest} is available`, detail: status.message || MANUAL_STEPS, tone: 'action' };
    case 'error':
      return { title: 'Update failed', detail: status.message ?? '', tone: 'error' };
    default:
      return status.state satisfies never;
  }
}

/** Whether a manual "Check for updates" makes sense right now. */
export function canCheck(status: UpdateStatus | undefined): boolean {
  return ['idle', 'current', 'available', 'ready', 'error'].includes(status?.state ?? '');
}

/** A newer download or a failed one is worth more than the restart hint. */
function readyDetail(status: UpdateStatus): string {
  if (status.next) return `Downloading ${status.next}…`;
  if (status.checking) return 'Checking for updates…';

  return status.message || 'Restart to apply it.';
}

function checked(at: string | undefined): string {
  const time = at ? Date.parse(at) : NaN;
  if (Number.isNaN(time)) return '';

  const ago = timeAgo(time);

  return ago === 'just now' ? 'Checked just now' : /\d$/.test(ago) ? `Checked ${ago}` : `Checked ${ago} ago`;
}
