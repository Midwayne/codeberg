import type { UpdateStatus } from '@agent/core/update/types.js';
import { timeAgo } from '../lib/utils';

export type UpdateTone = 'busy' | 'ok' | 'action' | 'error' | 'muted';

export type UpdateCopy = { title: string; detail: string; tone: UpdateTone };

/** What the Updates panel says for each launcher state. */
export function describeUpdate(status: UpdateStatus | undefined, installed: string): UpdateCopy {
  if (!status) return { title: 'Checking for updates…', detail: '', tone: 'busy' };

  const latest = status.latest ?? 'A new version';
  const current = status.current || installed;

  switch (status.state) {
    case 'unsupported':
      return { title: 'Updates are off for this copy', tone: 'muted',
        detail: status.message ?? 'Development builds don’t check for updates. Install a release to get them.' };
    case 'idle':
      return { title: 'Not checked yet', detail: 'Codeberg looks for updates shortly after it starts.', tone: 'muted' };
    case 'checking':
      return { title: 'Checking for updates…', detail: '', tone: 'busy' };
    case 'current':
      return { title: 'You’re up to date', tone: 'ok',
        detail: `${current} is the latest version.${checked(status.checkedAt)}` };
    case 'downloading':
      return { title: `Downloading ${latest}…`, tone: 'busy',
        detail: 'Keep working — you’ll be asked to restart when it’s ready.' };
    case 'ready':
      return { title: `${latest} is ready to install`, tone: 'action',
        detail: 'Restart to finish updating. Chats, projects, and settings are kept. If you don’t, it starts the next time you open Codeberg.' };
    case 'available':
      return { title: `${latest} is available`, tone: 'action',
        detail: 'This copy of Codeberg is updated from the terminal. Stop Codeberg, run this, then start it again:' };
    case 'error':
      return { title: 'Couldn’t update', detail: status.message ?? 'Try again in a moment.', tone: 'error' };
    default:
      return status.state satisfies never;
  }
}

/** Whether a manual "Check for updates" makes sense right now. */
export function canCheck(status: UpdateStatus | undefined): boolean {
  return ['idle', 'current', 'available', 'error'].includes(status?.state ?? '');
}

function checked(at: string | undefined): string {
  const time = at ? Date.parse(at) : NaN;
  if (Number.isNaN(time)) return '';

  const ago = timeAgo(time);

  return ago === 'just now' ? ' Checked just now.' : /\d$/.test(ago) ? ` Checked ${ago}.` : ` Checked ${ago} ago.`;
}
