import type { IncomingMessage, ServerResponse } from 'node:http';

import { EXPORT_TYPES, exportDataset, type ExportType } from '../../core/learning/export.js';
import type { LearningService } from '../../core/learning/service.js';
import { sendText } from '../http.js';

/** Download an approved dataset as JSONL; reading it changes nothing. */
export async function routeExport(
  req: IncomingMessage,
  res: ServerResponse,
  learning: LearningService,
  url: URL,
): Promise<void> {
  res.setHeader('Cache-Control', 'no-store');
  if (req.method !== 'GET') return sendText(res, 405, 'method not allowed');

  const type = url.searchParams.get('type') ?? '';
  if (!EXPORT_TYPES.includes(type as ExportType))
    return sendText(res, 400, `type must be one of: ${EXPORT_TYPES.join(', ')}`);

  const records = await exportDataset(learning.store, type as ExportType);
  const day = new Date().toISOString().slice(0, 10);

  res.writeHead(200, {
    'Content-Type': 'application/x-ndjson; charset=utf-8',
    'Content-Disposition': `attachment; filename="codeberg-${type}-${day}.jsonl"`,
  });
  res.end(
    records.map((record) => JSON.stringify(record)).join('\n') + (records.length ? '\n' : ''),
  );
}
