import type { IncomingMessage, ServerResponse } from 'node:http';

import {
  formatPortableMemory,
  loadPortableMemory,
  readPortableFormat,
} from '../../core/learning/portable/load.js';
import type { LearningService } from '../../core/learning/service.js';
import { sendText } from '../http.js';

const CONTENT_TYPES = {
  markdown: 'text/markdown; charset=utf-8',
  json: 'application/json; charset=utf-8',
};
const EXTENSIONS = { markdown: 'md', json: 'json' };

/** A download of the project's portable memory pack; 409 until the user opts in. */
export async function routePortable(
  req: IncomingMessage,
  res: ServerResponse,
  learning: LearningService,
  url: URL,
): Promise<void> {
  res.setHeader('Cache-Control', 'no-store');
  if (req.method !== 'GET') return sendText(res, 405, 'method not allowed');

  const format = readPortableFormat(url.searchParams.get('format'));

  const pack = await loadPortableMemory({
    store: learning.store,
    profile: learning.profile,
    settings: await learning.getSettings(),
  });

  const day = pack.generated_at.slice(0, 10);

  res.writeHead(200, {
    'Content-Type': CONTENT_TYPES[format],
    'Content-Disposition': `attachment; filename="codeberg-memory-${day}.${EXTENSIONS[format]}"`,
  });
  res.end(formatPortableMemory(pack, format));
}
