import { once } from 'node:events';
import { createServer, type IncomingMessage, type Server } from 'node:http';
import { join } from 'node:path';
import { cancelBrowserTasks } from '../../core/browser/runner.js';
import { listenWeb } from '../listener.js';

async function cancel(request: IncomingMessage, settingsPath: string): Promise<number> {
  if (request.method !== 'POST' || request.url !== '/cancel') return 404;

  const headers = request.headers;
  if (headers.origin !== undefined ||
      headers['transfer-encoding'] !== undefined ||
      (headers['content-length'] ?? '0') !== '0') return 400;

  await cancelBrowserTasks(settingsPath);

  return 204;
}

/** Dedicated owner-only socket. Never mount this handler on the browser listener. */
export async function listenBrowserCancellation(socket: string, home: string): Promise<Server> {
  if (!socket) throw new Error('Browser cancellation requires a private socket.');

  const settingsPath = join(home, 'tool-settings.json');
  const server = createServer((request, response) => {
    response.setHeader('Connection', 'close');

    void cancel(request, settingsPath).then(
      (status) => response.writeHead(status).end(),
      () => response.writeHead(500).end(),
    );
  });

  listenWeb(server, 0, socket);
  await once(server, 'listening');

  return server;
}
