// Replace managed search before the browser server can contact the launcher.
import { appendFileSync, existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const home = process.env.HOME;
const endpoint = 'http://127.0.0.1:40000';
const token = 'synthetic-search-token';

process.env.CODEBERG_SEARCH_CONTROL_URL = endpoint;
process.env.CODEBERG_SEARCH_CONTROL_TOKEN = token;
process.env.CODEBERG_UPDATE_CONTROL_URL = 'http://127.0.0.1:40001';
process.env.CODEBERG_UPDATE_CONTROL_TOKEN = 'synthetic-update-token';

const fetch = globalThis.fetch;

globalThis.fetch = async (input, options) => {
  if (String(input) !== endpoint) return fetch(input, options);

  if (options.headers.Authorization !== `Bearer ${token}`) return new Response(null, { status: 403 });

  appendFileSync(join(home, 'dispatch'), options.method + '\n');

  const fixture = join(home, 'search-reply.json');
  if (!existsSync(fixture)) return Response.json({ status: 'starting' });

  const { code, body } = JSON.parse(readFileSync(fixture, 'utf8'));

  return new Response(body, { status: code });
};
