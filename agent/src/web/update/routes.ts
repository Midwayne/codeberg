import type { IncomingMessage, ServerResponse } from 'node:http';
import { readBody, requireJsonMutation, sameOrigin, sendJson, sendText } from '../http.js';
import { HttpError, invalidRequest } from '../../core/http-error.js';
import { errorMessage } from '../../core/errors.js';
import type { UpdateControl } from './control.js';

export const UPDATE_PATHS = ['/api/update', '/api/update/check', '/api/update/restart'] as const;

/**
 * `GET /api/update` reports the launcher's update state; `POST /api/update/check`
 * looks for a release now, and `POST /api/update/restart` restarts into it.
 * Posts need a same-origin JSON request, so other sites cannot trigger them.
 */
export async function routeUpdate(req: IncomingMessage, res: ServerResponse, control: UpdateControl, path: string) {
  if (!sameOrigin(req)) return sendText(res, 403, 'Cross-origin update requests are not allowed.');

  res.setHeader('Cache-Control', 'no-store');
  try {
    if (path === '/api/update') {
      if (req.method !== 'GET') return sendText(res, 405, 'method not allowed');

      return sendJson(res, 200, await control.status());
    }

    if (!requireJsonMutation(req, res, 'POST', 'update requests')) return;

    if (path === '/api/update/check') return sendJson(res, 200, await control.check());

    const version = await restartVersion(req);

    return sendJson(res, 202, await control.restart(version));
  } catch (error) {
    return sendJson(res, error instanceof HttpError ? error.status : 503,
      { error: errorMessage(error, 'Update service unavailable. Retry.') });
  }
}

// A missing version lets the launcher use any ready release. Keep legacy
// empty requests distinct from invalid selections.
async function restartVersion(req: IncomingMessage): Promise<string | undefined> {
  const bytes = await readBody(req, 4096, 'Restart request exceeds 4 KB. Check for updates and retry.');
  if (!bytes.length) return undefined;

  const message = 'Invalid restart request. Check for updates and retry.';
  let body: unknown;

  try {
    body = JSON.parse(bytes.toString('utf8'));
  } catch {
    throw invalidRequest(message);
  }

  if (!body || typeof body !== 'object' || Array.isArray(body)) throw invalidRequest(message);
  if (!Object.keys(body).length) return undefined;

  if (!('version' in body) || typeof body.version !== 'string') throw invalidRequest(message);

  return body.version;
}
