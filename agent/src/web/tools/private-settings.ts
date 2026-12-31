import { request, type IncomingMessage } from 'node:http';
import { dirname, join } from 'node:path';
import { isToolSettings, type ToolSettings } from '../../core/web/types.js';
import { ToolSettingsError, type ToolSettingsStore } from './settings.js';
import { disabledEnvironment, turnEnvironment } from './turn-environment.js';

type Action = 'current' | 'restore' | 'environment' | 'update';
type Tools = Pick<ToolSettingsStore, 'current' | 'restore' | 'environment' | 'update'>;

const publicFields: ReadonlySet<string> = new Set<keyof ToolSettings>([
  'browserUse', 'browserVision', 'proactive', 'webSearch', 'allowed', 'provider', 'status', 'message', 'proactiveTokens',
]);

function unavailable(action: Action): ToolSettingsError {
  const message = action === 'update'
    ? 'Save unconfirmed. Reload Tools before retrying.'
    : 'Tool settings unavailable. Restart Codeberg and retry.';

  return new ToolSettingsError(message, 503);
}

async function read(response: IncomingMessage): Promise<unknown> {
  const chunks: Buffer[] = [];
  let bytes = 0;

  for await (const chunk of response) {
    bytes += chunk.length;
    if (bytes > 64 * 1024) throw new Error('Oversized Tools reply.');

    chunks.push(chunk);
  }

  const text = new TextDecoder('utf-8', { fatal: true }).decode(Buffer.concat(chunks));

  return JSON.parse(text);
}

/** The caller chooses the action. Browser input is always nested inside change. */
export class PrivateToolSettings implements Tools {
  private readonly socketPath: string;
  private readonly path: string;

  constructor(webSocket: string, home: string) {
    this.socketPath = join(dirname(webSocket), 't.sock');
    this.path = join(home, 'tool-settings.json');
  }

  current(signal?: AbortSignal): Promise<ToolSettings> {
    return this.snapshot('current', undefined, signal);
  }

  restore(): Promise<ToolSettings> {
    return this.snapshot('restore');
  }

  update(change: unknown): Promise<ToolSettings> {
    return this.snapshot('update', change);
  }

  async environment(): Promise<NodeJS.ProcessEnv> {
    try {
      return turnEnvironment(await this.send('environment'), this.path);
    } catch {
      return disabledEnvironment(this.path);
    }
  }

  private async snapshot(action: Exclude<Action, 'environment'>, change?: unknown, signal?: AbortSignal) {
    signal?.throwIfAborted();
    const value = await this.send(action, change, signal);

    if (!isToolSettings(value) || Object.keys(value).some((key) => !publicFields.has(key))) {
      throw unavailable(action);
    }

    return value;
  }

  private async send(action: Action, change?: unknown, signal?: AbortSignal): Promise<unknown> {
    const deadline = AbortSignal.timeout(18_000);
    const options = {
      socketPath: this.socketPath,
      path: '/tools',
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      agent: false as const,
      signal: signal ? AbortSignal.any([signal, deadline]) : deadline,
    };

    const response = await new Promise<IncomingMessage>((resolve, reject) => {
      const call = request(options, resolve);
      call.once('error', () => reject(unavailable(action)));
      call.end(JSON.stringify({ action, change }));
    });

    const value = await read(response).catch(() => {
      throw unavailable(action);
    });
    if (response.statusCode === 200) return value;

    const status = response.statusCode;
    if (status && [400, 409, 413, 503].includes(status) && value && typeof value === 'object' &&
        'code' in value && typeof value.code === 'string' && 'message' in value && typeof value.message === 'string') {
      throw new ToolSettingsError(value.message, status);
    }

    throw unavailable(action);
  }
}
