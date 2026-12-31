import { HttpError } from '../../core/http-error.js';
import { publicUpdateStatus, type UpdateStatus } from '../../core/update/types.js';
import { containsLauncherControl, launcherControls } from '../launcher-controls.js';

const UNAVAILABLE = 'Update service unavailable. Restart Codeberg and retry.';

/**
 * Talks to the launcher's private update bridge. Without one (the browser
 * server started directly, not by `codeberg`), updates are unsupported here.
 */
export class UpdateControl {
  private readonly env: NodeJS.ProcessEnv;
  private readonly fetch: typeof fetch;

  constructor(options: { env?: NodeJS.ProcessEnv; fetch?: typeof fetch } = {}) {
    this.env = options.env ?? launcherControls();
    this.fetch = options.fetch ?? globalThis.fetch;
  }

  status(): Promise<UpdateStatus> {
    return this.call('GET', '/');
  }

  /** Starts a check, which downloads a newer release when this install can. */
  check(): Promise<UpdateStatus> {
    return this.call('POST', '/check');
  }

  /**
   * Asks the launcher to restart into the downloaded release. `version` is
   * the one the page showed; the launcher refuses if a newer one replaced it.
   */
  restart(version?: string): Promise<UpdateStatus> {
    return this.call('POST', '/restart', version ? JSON.stringify({ version }) : undefined);
  }

  private async call(method: string, path: string, body?: string): Promise<UpdateStatus> {
    const base = this.env.CODEBERG_UPDATE_CONTROL_URL;
    if (!base) return unmanaged();

    const response = await this.fetch(new URL(path, base), {
      method,
      headers: { Authorization: `Bearer ${this.env.CODEBERG_UPDATE_CONTROL_TOKEN ?? ''}` },
      body,
      signal: AbortSignal.timeout(5000),
    }).catch(() => {
      throw new HttpError(503, UNAVAILABLE);
    });

    if (response.status === 409) throw new HttpError(409, await refusal(response, this.env));
    if (!response.ok) throw new HttpError(503, UNAVAILABLE);

    const status = publicUpdateStatus(await response.json().catch(() => undefined));
    if (!status || Object.values(status).some((value) => containsLauncherControl(this.env, value))) {
      throw new HttpError(503, 'Invalid update service response. Restart Codeberg and retry.');
    }

    return status;
  }
}

/** The launcher's own reason for refusing a restart, kept short. */
async function refusal(response: Response, env: NodeJS.ProcessEnv): Promise<string> {
  const text = (await response.text().catch(() => '')).trim();

  if (!text || text.length > 200 || containsLauncherControl(env, text)) {
    return 'No update is ready yet.';
  }

  return text;
}

function unmanaged(): UpdateStatus {
  return {
    state: 'unsupported',
    current: '',
    automatic: false,
    message: 'Start Codeberg with the codeberg command to get updates in the app.',
  };
}
