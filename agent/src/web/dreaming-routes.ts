import type { IncomingMessage, ServerResponse } from 'node:http';
import { dreamingSummary } from '../core/learning/dreaming/review.js';
import type { DreamingDecision } from '../core/learning/dreaming/types.js';
import { redactSecrets } from '../core/learning/redact.js';
import type { LearningService } from '../core/learning/service.js';
import { writeModuleLog } from '../core/module-log.js';
import { readJson, sameOrigin, sendJson, sendText } from './http.js';

const PATH = '/api/learning/dreaming';

export async function routeDreaming(
  req: IncomingMessage,
  res: ServerResponse,
  learning: LearningService,
  url: URL,
): Promise<void> {
  res.setHeader('Cache-Control', 'no-store');
  const invalidWrite = validateDreamingWrite(req);
  if (invalidWrite) return sendText(res, invalidWrite.status, invalidWrite.message);

  // Not-found and conflict errors carry their status to the server's error handler.
  if (url.pathname === PATH) {
    return await routeDreamingRoot(req, res, learning);
  }

  const id = url.pathname.slice(PATH.length + 1);
  if (!/^dream-[a-z0-9-]{1,70}$/.test(id))
    return sendText(res, 400, 'invalid dreaming report id');

  if (req.method === 'GET') {
    const report = await learning.dreamingReports.get(id);
    if (!report) return sendText(res, 404, 'dreaming report not found');

    const inEffect = await reportsInEffect(learning);

    return sendJson(res, 200, {
      ...report,
      ...(report.status === 'applied' && inEffect ? { in_effect: inEffect.has(report.id) } : {}),
    });
  }

  if (req.method !== 'POST') return sendText(res, 405, 'method not allowed');

  const body = await readJson(req);
  if (
    !body ||
    typeof body.action !== 'string' ||
    !['apply', 'undo', 'dismiss'].includes(body.action)
  )
    return sendText(res, 400, 'invalid dreaming action');

  return sendJson(res, 200, await learning.decideDreaming(id, body.action as DreamingDecision));
}

async function routeDreamingRoot(
  req: IncomingMessage,
  res: ServerResponse,
  learning: LearningService,
): Promise<void> {
  if (req.method === 'POST') return sendJson(res, 202, await learning.requestDreaming());

  if (req.method !== 'GET') return sendText(res, 405, 'method not allowed');

  const [reports, inEffect, pending, processing, failed] = await Promise.all([
    learning.dreamingReports.list(),
    reportsInEffect(learning),
    learning.queue.list('pending'),
    learning.queue.list('processing'),
    learning.queue.list('failed'),
  ]);

  // A newer report supersedes older failures; showing them would imply it is still broken.
  const latest = reports[0]?.created_at ?? '';
  const current = failed.filter((job) => job.updated_at > latest);

  return sendJson(res, 200, {
    reports: reports.slice(0, 20).map((report) => dreamingSummary(report, inEffect)),
    jobs: [...pending, ...processing, ...current]
      .filter((job) => job.type === 'consolidate_knowledge')
      .sort((a, b) => b.created_at.localeCompare(a.created_at))
      .slice(0, 5)
      .map(({ job_id, interaction_id, status, last_error, next_attempt_at }) => ({
        job_id,
        interaction_id,
        status,
        last_error: redactSecrets(last_error),
        next_attempt_at,
      })),
    canGenerate: learning.knowledgeEnabled,
  });
}

/**
 * Best-effort: this checks current source files, and a repository that cannot
 * be read must not stop the page from loading. The flag is then left out.
 */
async function reportsInEffect(learning: LearningService): Promise<Set<string> | undefined> {
  try {
    return await learning.store.dreamingInEffect();
  } catch (error) {
    writeModuleLog('agent', 'dreaming_in_effect_failed', { error: String(error) });

    return undefined;
  }
}

function validateDreamingWrite(
  req: IncomingMessage,
): { status: number; message: string } | undefined {
  if (req.method === 'POST') {
    if (!sameOrigin(req)) {
      return { status: 403, message: 'cross-origin knowledge changes are not allowed' };
    }

    if (!req.headers['content-type']?.startsWith('application/json'))
      return { status: 415, message: 'application/json required' };
  }

  return undefined;
}
