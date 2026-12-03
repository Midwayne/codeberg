import type { IncomingMessage, ServerResponse } from 'node:http';

import type { LearningService } from '../../core/learning/service.js';
import { redactSecrets } from '../../core/learning/redact.js';
import type { CodebaseLearningsStatus } from '../../core/learning/codebase/types.js';
import { sameOrigin, sendJson, sendText } from '../http.js';
import { LEARNING_PATH } from './paths.js';

/** GET: the latest codebase study and its notes. POST: study now. */
export async function routeCodebase(
  req: IncomingMessage,
  res: ServerResponse,
  learning: LearningService,
  url: URL,
): Promise<void> {
  res.setHeader('Cache-Control', 'no-store');
  if (url.pathname !== `${LEARNING_PATH}/codebase`) return sendText(res, 404, 'not found');

  if (req.method === 'GET') return sendJson(res, 200, shown(await learning.codebase.status()));

  if (req.method !== 'POST') return sendText(res, 405, 'method not allowed');
  if (!sameOrigin(req)) return sendText(res, 403, 'cross-origin study requests are not allowed');

  return sendJson(res, 202, shown(await learning.codebase.request()));
}

/** Errors can quote a provider response, so secrets are redacted before they reach the page. */
function shown(status: CodebaseLearningsStatus): CodebaseLearningsStatus {
  return status.error ? { ...status, error: redactSecrets(status.error) } : status;
}
