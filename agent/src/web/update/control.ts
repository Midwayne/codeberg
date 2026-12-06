import { HttpError } from '../../core/http-error.js';
import { isUpdateStatus, type UpdateStatus } from '../../core/update/types.js';

const UNAVAILABLE = 'Update service unavailable. Restart Codeberg and retry.';

/**
 * Talks to the launcher's private update bridge. Without one (the browser
 * server started directly, not by `codeberg`), updates are unsupported here.
 */
export class UpdateControl {
  private readonly env: NodeJS.ProcessEnv;
  private readonly fetch: typeof fetch;

  constructor(options: { env?: NodeJS.ProcessEnv; fetch?: typeof fetch } = {}) {
    this.env = options.env ?? process.env;
    this.fetch = options.fetch ?? globalThis.fetch;
  }

  status(): Promise<UpdateStatus> {
    return this.call('GET', '/');
  }

  /** Starts a check, which downloads a newer release when this install can. */
  check(): Promise<UpdateStatus> {
    return this.call('POST', '/check');
  }

  /** Asks the launcher to restart into the downloaded release. */
  restart(): Promise<UpdateStatus> {
    return this.call('POST', '/restart');
  }

  private async call(method: string, path: string): Promise<UpdateStatus> {
    const base = this.env.CODEBERG_UPDATE_CONTROL_URL;
    if (!base) return unmanaged();

    const response = await this.fetch(new URL(path, base), {
      method,
      headers: { Authorization: `Bearer ${this.env.CODEBERG_UPDATE_CONTROL_TOKEN ?? ''}` },
      signal: AbortSignal.timeout(5000),
    }).catch(() => {
      throw new HttpError(503, UNAVAILABLE);
    });

    if (response.status === 409) throw new HttpError(409, 'No update is ready yet.');
    if (!response.ok) throw new HttpError(503, UNAVAILABLE);

    const status: unknown = await response.json().catch(() => undefined);
    if (!isUpdateStatus(status)) throw new HttpError(503, 'Invalid update service response. Restart Codeberg and retry.');

    return status;
  }
}

function unmanaged(): UpdateStatus {
  return {
    state: 'unsupported',
    current: '',
    automatic: false,
    message: 'Start Codeberg with the codeberg command to get updates in the app.',
  };
}
