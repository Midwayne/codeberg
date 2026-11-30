import type { IncomingMessage, ServerResponse } from 'node:http';

import { DaemonClient } from '../core/client.js';
import { sendJson, sendText } from './http.js';
import { readCitedSource } from './source-read.js';

export { readCitedSource, type CitedSource } from './source-read.js';

/** Reads the file behind a chat citation so the UI can show it beside the chat. */
export const SOURCE_PATH = '/api/source';

/** Upper bound for one citation's reads across every repo. */
const READ_TIMEOUT_MS = 15_000;

export async function routeSource(req: IncomingMessage, res: ServerResponse, url: URL, daemonUrl?: string) {
  if (req.method !== 'GET') return sendText(res, 405, 'method not allowed');

  if (!daemonUrl) return sendText(res, 503, 'Code search is not available.');

  const path = url.searchParams.get('path')?.trim() ?? '';
  const line = Number(url.searchParams.get('line') ?? '1');

  if (!path || !Number.isInteger(line) || line < 1) {
    return sendText(res, 400, 'A path and a positive line are required.');
  }

  const signal = requestSignal(res);

  try {
    const source = await readCitedSource(new DaemonClient(daemonUrl), path, line, signal);
    if (!source) return sendText(res, 404, `${path} was not found in this project.`);

    sendJson(res, 200, source);
  } catch (error) {
    if (!signal.aborted) throw error;

    // A closed connection has no one to answer; a timeout still gets a reply.
    if (!res.destroyed) sendText(res, 504, 'Reading this file took too long.');
  }
}

/* Aborts when the browser drops the request (switching citations cancels it) or reads run too long. */
function requestSignal(res: ServerResponse): AbortSignal {
  const closed = new AbortController();

  res.on('close', () => {
    if (!res.writableEnded) closed.abort();
  });

  return AbortSignal.any([closed.signal, AbortSignal.timeout(READ_TIMEOUT_MS)]);
}
