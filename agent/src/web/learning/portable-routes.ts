import type { IncomingMessage, ServerResponse } from 'node:http';

import {
  ensurePortableActive,
  formatPortableMemory,
  readPortableFormat,
} from '../../core/learning/portable/load.js';
import { portableBackfillJobId } from '../../core/learning/portable/jobs.js';
import { isOutage } from '../../core/learning/queue/policy.js';
import { redactSecrets } from '../../core/learning/redact.js';
import type { LearningService } from '../../core/learning/service.js';
import { sendJson, sendText } from '../http.js';
import { LEARNING_PATH } from './paths.js';

const PORTABLE_PATH = `${LEARNING_PATH}/portable`;

/**
 * Why porting stopped, only while findings still wait for it. An outage resumes
 * on its own after the cool-down; anything else once those findings change.
 */
async function stalledBackfill(
  learning: LearningService,
  pending: number,
): Promise<{ error: string; outage: boolean } | undefined> {
  const job = await learning.queue.get(portableBackfillJobId());
  if (!pending || job?.status !== 'failed') return undefined;

  return {
    error: redactSecrets(job.last_error ?? 'unknown error'),
    outage: isOutage(job.last_error_category),
  };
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
      stalled: await stalledBackfill(learning, pack.pending),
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
