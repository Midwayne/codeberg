import type { ServerResponse } from 'node:http';

/** Stop cooperative work when the client disconnects before the response ends. */
export function responseAbortSignal(response: ServerResponse): AbortSignal {
  const controller = new AbortController();
  const close = () => {
    if (!response.writableEnded) controller.abort();
  };

  response.once('close', close);
  response.once('finish', () => response.removeListener('close', close));
  if (response.destroyed && !response.writableEnded) controller.abort();

  return controller.signal;
}
