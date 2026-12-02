import type { IncomingMessage, ServerResponse } from 'node:http';

import {
  ensurePortableActive,
  formatPortableMemory,
  readPortableFormat,
} from '../../core/learning/portable/load.js';
import { portableBackfillJobId } from '../../core/learning/portable/jobs.js';
import { redactSecrets } from '../../core/learning/redact.js';
import type { LearningService } from '../../core/learning/service.js';
import { sendJson, sendText } from '../http.js';
import { LEARNING_PATH } from './paths.js';

const PORTABLE_PATH = `${LEARNING_PATH}/portable`;

async function stalledBackfill(learning: LearningService): Promise<string | undefined> {
  const job = await learning.queue.get(portableBackfillJobId());

  return job?.status === 'failed' ? redactSecrets(job.last_error ?? 'unknown error') : undefined;
}
const CONTENT_TYPES = {
  markdown: 'text/markdown; charset=utf-8',
  json: 'application/json; charset=utf-8',
};
const EXTENSIONS = { markdown: 'md', json: 'json' };

/** The project's portable memory pack, as a download or a status summary; 409 until opted in. */
export async function routePortable(
  req: IncomingMessage,
  res: ServerResponse,
  learning: LearningService,
  url: URL,
): Promise<void> {
  res.setHeader('Cache-Control', 'no-store');
  if (req.method !== 'GET') return sendText(res, 405, 'method not allowed');

  if (url.pathname !== PORTABLE_PATH && url.pathname !== `${PORTABLE_PATH}/status`)
    return sendText(res, 404, 'not found');

  ensurePortableActive(await learning.getSettings());

  // Reject a bad format before writing anything.
  const format = readPortableFormat(url.searchParams.get('format'));
  // Read-only: status checks and downloads never rewrite the files other agents read.
  const pack = await learning.portable.assemble();

  if (url.pathname.endsWith('/status'))
    return sendJson(res, 200, {
      // A backfill that failed for good waits for its findings to change; say why.
      stalled: await stalledBackfill(learning),
      entries: pack.entries.length,
      notes: pack.notes.length,
      pending: pack.pending,
      skipped: pack.skipped,
      learning_model: learning.hasLearningModel,
      generated_at: pack.generated_at,
      markdown_path: learning.portable.files.markdownPath,
      json_path: learning.portable.files.jsonPath,
    });

  res.writeHead(200, {
    'Content-Type': CONTENT_TYPES[format],
    'Content-Disposition': `attachment; filename="codeberg-memory-${pack.generated_at.slice(0, 10)}.${EXTENSIONS[format]}"`,
  });
  res.end(formatPortableMemory(pack, format));
}
