import { readCapped } from '../core/web/response.js';

const MAX_RESPONSE_BYTES = 64 * 1024;

const CONTROL_KEYS = [
  'CODEBERG_SEARCH_CONTROL_URL',
  'CODEBERG_SEARCH_CONTROL_TOKEN',
  'CODEBERG_UPDATE_CONTROL_URL',
  'CODEBERG_UPDATE_CONTROL_TOKEN',
] as const;

let controls: NodeJS.ProcessEnv | undefined;

/**
 * Removes the launcher's control-bridge addresses and tokens from `env` and
 * returns them, so shells, MCP servers, and other processes started from
 * `env` cannot stop or restart Codeberg.
 */
export function takeLauncherControls(env: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  const taken: NodeJS.ProcessEnv = {};

  for (const key of CONTROL_KEYS) {
    taken[key] = env[key];
    delete env[key];
  }

  return taken;
}

/** This server's control-bridge settings, taken out of `process.env` on first use. */
export function launcherControls(): NodeJS.ProcessEnv {
  controls ??= takeLauncherControls(process.env);

  return controls;
}

/** Keep private bridge addresses and credentials out of browser-facing text. */
export function containsLauncherControl(env: NodeJS.ProcessEnv, value: unknown): boolean {
  if (typeof value !== 'string') return false;

  return CONTROL_KEYS.some((key) => {
    const setting = env[key];

    return Boolean(setting && value.includes(setting));
  });
}

/** Both private controls return short UTF-8 responses, including update refusals. */
export async function launcherReply(response: Response): Promise<string | undefined> {
  const reply = await readCapped(response, MAX_RESPONSE_BYTES, { fatal: true }).catch(() => undefined);

  return reply?.truncated ? undefined : reply?.body;
}
