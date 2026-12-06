import type { UpdateState, UpdateStatus } from '@agent/core/update/types.js';

export const DEMO_UPDATE_STATES = ['current', 'downloading', 'ready', 'available', 'error'] as const satisfies UpdateState[];

const NOTES = 'https://github.com/Midwayne/codeberg/releases/tag/v9.9.0';

let status: UpdateStatus = { state: 'current', current: 'v9.8.0', automatic: true };
let restarting = false;

/** Shows one launcher update state; the demo bar picks it. */
export function setDemoUpdate(state: UpdateState): void {
  status = {
    state,
    current: 'v9.8.0',
    latest: state === 'current' ? 'v9.8.0' : 'v9.9.0',
    automatic: state !== 'available',
    checkedAt: new Date(Date.now() - 4 * 60_000).toISOString(),
    ...(state !== 'current' && { notesUrl: NOTES }),
    ...(state === 'downloading' && { progress: 0.42 }),
    ...(state === 'available' && { command: 'git pull && ./launcher/update.sh' }),
    ...(state === 'error' && { message: 'Download failed: connection reset.' }),
  };
}

/** The restart answers once with a failure, as the real server goes away, then comes back updated. */
export function updateDemoResponse(url: URL, init?: RequestInit): Response | undefined {
  if (url.pathname === '/api/update') {
    if (!restarting) return Response.json(status);

    // The server comes back on the version it restarted into.
    restarting = false;
    status = { state: 'current', current: status.latest ?? status.current, latest: status.latest, automatic: true };

    return new Response('restarting', { status: 503 });
  }

  if (url.pathname === '/api/update/check' && init?.method === 'POST') {
    status = { ...status, state: status.state === 'available' ? 'available' : 'current' };

    return Response.json(status);
  }

  if (url.pathname === '/api/update/restart' && init?.method === 'POST') {
    if (status.state !== 'ready') return new Response('No update is ready yet.', { status: 409 });

    restarting = true;

    return Response.json(status, { status: 202 });
  }

  return undefined;
}
