// Replace the update bridge before the application can issue a request.
import { appendFileSync, existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const home = process.env.HOME;
const base = 'http://127.0.0.1:1';
const marker = 'synthetic-control-marker';

process.env.CODEBERG_UPDATE_CONTROL_URL = base;
process.env.CODEBERG_UPDATE_CONTROL_TOKEN = marker;

const fetch = globalThis.fetch;
const current = { current: 'fixture', automatic: true };

globalThis.fetch = async (input, options) => {
  const url = new URL(String(input));
  if (url.origin !== base) return fetch(input, options);

  if (options.headers.Authorization !== `Bearer ${marker}`) return new Response(null, { status: 403 });

  appendFileSync(join(home, 'control-log'), `${options.method} ${url.pathname}\n`);
  const fixture = join(home, 'bridge-reply.json');
  if (existsSync(fixture)) {
    const { code, body } = JSON.parse(readFileSync(fixture, 'utf8'));

    return new Response(body, { status: code });
  }

  if (existsSync(join(home, 'invalid-status'))) return Response.json({ state: 'unknown' });

  if (existsSync(join(home, 'extra-status'))) {
    return Response.json({ ...current, state: 'idle', diagnostics: { marker } });
  }

  if (existsSync(join(home, 'private-message'))) {
    if (url.pathname === '/restart') return new Response(`Refused: ${marker}`, { status: 409 });

    return Response.json({ ...current, state: 'error', message: `Failed: ${marker}` });
  }

  if (url.pathname === '/restart' && JSON.parse(options.body).version !== 'fixture-next') {
    return new Response('Version changed', { status: 409 });
  }

  return Response.json({ ...current, state: url.pathname === '/' ? 'idle' : 'ready' });
};
