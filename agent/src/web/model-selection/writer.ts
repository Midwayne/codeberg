import { createHash } from 'node:crypto';
import { request } from 'node:http';
import { dirname, join } from 'node:path';

import { HttpError } from '../../core/http-error.js';

export type ModelWriter = (prior: Buffer | undefined, document: Record<string, unknown>) => Promise<void>;

export function privateWriter(socket: string): ModelWriter {
  const socketPath = join(dirname(socket), 'm.sock');

  return async (prior, document) => {
    const revision = prior ? createHash('sha256').update(prior).digest('hex') : 'missing';
    const data = JSON.stringify(document, null, 2) + '\n';

    await commit(socketPath, revision, data);
  };
}

function commit(socketPath: string, revision: string, data: string): Promise<void> {
  return new Promise((resolve, reject) => {
    const options = {
      socketPath,
      path: '/model-settings',
      method: 'PUT',
      agent: false as const,
      headers: { 'X-Codeberg-Prior': revision, 'Content-Type': 'application/json' },
    };

    // An acknowledgement can be lost after replacement. Never retry or
    // write locally when this invocation delegated ownership to the daemon.
    const uncertain = () => reject(new HttpError(503, 'Save unconfirmed. Reload Models before retrying.'));
    const req = request(options, (response) => {
      response.resume();
      switch (response.statusCode) {
        case 204:
          return resolve();
        case 409:
          return reject(new HttpError(409, 'Settings changed. Reload Models before saving.'));
        case 413:
          return reject(new HttpError(413, 'Reduce model settings to 1 MiB or less.'));
        default:
          return uncertain();
      }
    });

    req.once('error', uncertain);
    req.setTimeout(10_000, () => req.destroy(new Error('Save timed out')));
    req.end(data);
  });
}
