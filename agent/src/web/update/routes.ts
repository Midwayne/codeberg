import type { IncomingMessage, ServerResponse } from 'node:http';
import { readJson, requireJsonMutation, sameOrigin, sendJson, sendText } from '../http.js';
import { HttpError } from '../../core/http-error.js';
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

    const body = await readJson(req);
    const version = typeof body?.version === 'string' ? body.version : undefined;

    return sendJson(res, 202, await control.restart(version));
  } catch (error) {
    return sendJson(res, error instanceof HttpError ? error.status : 503,
      { error: errorMessage(error, 'Update service unavailable. Retry.') });
  }
}
