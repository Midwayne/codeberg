import { cancelBrowserTasks } from '../../core/browser/runner.js';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { isMissing, writeJsonAtomic } from '../../core/fs.js';
import { codebergHome } from '../../core/paths.js';
import { webConfigFromEnv } from '../../core/web/config.js';
import type { ToolSettings } from '../../core/web/types.js';
import { errorMessage } from '../../core/errors.js';
import { HttpError } from '../../core/http-error.js';
import { envEnabled } from '../../core/env-flag.js';
import { proactiveBudget } from '../../core/proactive/config.js';
import { launcherControls } from '../launcher-controls.js';

const KEYS = ['webSearch', 'browserUse', 'browserVision', 'proactive'] as const;

/** Switches that need web access; proactive waits do not. */
const WEB_KEYS = ['webSearch', 'browserUse', 'browserVision'] as const;

type Preference = Record<(typeof KEYS)[number], boolean>;

/** The preference, and whether proactive came from the file rather than CODEBERG_PROACTIVE_USE. */
type Stored = Preference & { proactiveSaved: boolean };

type SearchStatus = { status: 'disabled' | 'starting' | 'ready' | 'error'; url?: string; message?: string };

export class ToolSettingsError extends HttpError {
  constructor(message: string, status = 400) {
    super(status, message);
  }
}

/** One global preference; no model or selected project is required. */
export class ToolSettingsStore {
  private readonly env: NodeJS.ProcessEnv;
  private readonly controls: NodeJS.ProcessEnv;
  private readonly path: string;
  private readonly fetch: typeof fetch;
  private writing: Promise<unknown> = Promise.resolve();

  constructor(options: { home?: string; env?: NodeJS.ProcessEnv; fetch?: typeof fetch } = {}) {
    this.env = options.env ?? process.env;
    this.controls = options.env ?? launcherControls();
    this.path = join(options.home ?? codebergHome(this.env), 'tool-settings.json');
    this.fetch = options.fetch ?? globalThis.fetch;
  }

  current(): Promise<ToolSettings> {
    return this.serialize(async () => (await this.snapshot()).settings);
  }

  environment(): Promise<NodeJS.ProcessEnv> {
    return this.serialize(async () => {
      const { settings, url } = await this.snapshot();

      return { CODEBERG_WEB_SEARCH_USE: String(settings.webSearch && settings.status === 'ready'), CODEBERG_SEARXNG_URL: url,
        CODEBERG_BROWSER_USE: String(settings.browserUse), CODEBERG_BROWSER_VISION: String(settings.browserVision),
        CODEBERG_BROWSER_SETTINGS_PATH: this.path, CODEBERG_PROACTIVE_USE: String(settings.proactive) };
    }).catch(() => ({ CODEBERG_WEB_SEARCH_USE: 'false', CODEBERG_SEARXNG_URL: '',
      CODEBERG_BROWSER_USE: 'false', CODEBERG_BROWSER_VISION: 'false', CODEBERG_BROWSER_SETTINGS_PATH: this.path,
      CODEBERG_PROACTIVE_USE: 'false' }));
  }

  update(input: unknown): Promise<ToolSettings> {
    return this.serialize(async () => {
      const values = validUpdate(input);
      if (WEB_KEYS.some((key) => values[key] === true) && !webConfigFromEnv(this.env).enabled)
        throw new ToolSettingsError('Web access is disabled by CODEBERG_WEB_USE=false.');

      // A broken file may still be repaired by turning a switch off.
      const previous = await this.preference().catch((error) => {
        if (!KEYS.some((key) => values[key] === false)) throw error;

        return { webSearch: false, browserUse: false, browserVision: false, proactive: false, proactiveSaved: false };
      });

      // An unsaved proactive choice keeps following CODEBERG_PROACTIVE_USE.
      const keys = KEYS.filter((key) => key !== 'proactive' || values.proactive !== undefined || previous.proactiveSaved);
      const next = Object.fromEntries(keys.map((key) => [key, values[key] ?? previous[key]])) as Partial<Preference>;

      // Marks proactive as the user's own choice; older builds wrote it without one.
      await writeJsonAtomic(this.path, next.proactive === undefined ? next : { ...next, proactiveChosen: true });
      if (!next.browserUse) await cancelBrowserTasks(this.path);

      return (await this.snapshot()).settings;
    });
  }

  private serialize<T>(action: () => Promise<T>): Promise<T> {
    const pending = this.writing.then(action);
    this.writing = pending.catch(() => undefined);

    return pending;
  }

  private async preference(): Promise<Stored> {
    // Before it is saved here, proactive waits follow CODEBERG_PROACTIVE_USE.
    const proactive = envEnabled(this.env.CODEBERG_PROACTIVE_USE);

    try {
      const stored = JSON.parse(await readFile(this.path, 'utf8'));
      if (typeof stored?.webSearch !== 'boolean' ||
        KEYS.some((key) => stored[key] !== undefined && typeof stored[key] !== 'boolean')) throw new SyntaxError('Invalid tool settings.');

      // Only a choice made in Settings overrides the env; older builds always wrote `proactive: false`.
      const saved = stored.proactiveChosen === true && stored.proactive !== undefined;

      return { webSearch: stored.webSearch, browserUse: stored.browserUse ?? false,
        browserVision: stored.browserVision ?? false, proactive: saved ? stored.proactive : proactive,
        proactiveSaved: saved };
    } catch (error) {
      if (error instanceof SyntaxError)
        throw new Error('Saved tool settings are invalid. Open the config directory, repair or remove tool-settings.json, and retry.');
      if (!isMissing(error)) throw error;

      // Nothing saved yet: every switch starts off until it is turned on in Settings → Tools.
      return { webSearch: false, browserUse: false, browserVision: false, proactive, proactiveSaved: false };
    }
  }

  private async snapshot(): Promise<{ settings: ToolSettings; url: string }> {
    const config = webConfigFromEnv(this.env);
    const preferences = await this.preference();
    const webSearch = config.enabled && preferences.webSearch;
    const browserUse = config.enabled && preferences.browserUse;
    const managed = Boolean(this.controls.CODEBERG_SEARCH_CONTROL_URL);
    const provider = config.searxngUrl ? 'external' : managed ? 'managed' : 'unavailable';
    const worker = managed ? await this.control(webSearch && provider === 'managed').catch(searchControlError) : undefined;
    const controlFailed = worker?.status === 'error' && (!webSearch || provider === 'managed');
    const status = controlFailed ? 'error' : !webSearch ? 'disabled'
      : provider === 'external' ? 'ready' : worker?.status ?? 'unavailable';
    const url = status === 'ready' ? config.searxngUrl || worker?.url || '' : '';

    return { settings: { webSearch, browserUse, browserVision: preferences.browserVision, proactive: preferences.proactive,
      proactiveTokens: proactiveBudget(this.env), allowed: config.enabled, provider, status,
      message: !config.enabled ? 'Web access is disabled by CODEBERG_WEB_USE=false.' : worker?.message }, url };
  }

  private async control(enabled: boolean): Promise<SearchStatus> {
    const response = await this.fetch(this.controls.CODEBERG_SEARCH_CONTROL_URL!, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${this.controls.CODEBERG_SEARCH_CONTROL_TOKEN ?? ''}` },
      body: JSON.stringify({ enabled }),
      // Leave time for the settings response before the UI's 20-second deadline.
      signal: AbortSignal.timeout(5000),
    });
    if (!response.ok) throw new Error('Web search service unavailable. Restart Codeberg and retry.');

    return validateSearchStatus(await response.json(), enabled);
  }
}

/** A partial update: at least one known switch, each a boolean. */
function validUpdate(input: unknown): Partial<Preference> {
  const values = input as Partial<Record<(typeof KEYS)[number], unknown>> | null;
  if (!values || typeof values !== 'object' || Array.isArray(values) || KEYS.every((key) => values[key] === undefined))
    throw new ToolSettingsError('Provide webSearch, browserUse, browserVision, or proactive as a boolean.');

  for (const key of KEYS) {
    if (values[key] !== undefined && typeof values[key] !== 'boolean')
      throw new ToolSettingsError(`${key} must be a boolean.`);
  }

  return values as Partial<Preference>;
}

function searchControlError(error: unknown): SearchStatus {
  return { status: 'error', message: errorMessage(error, 'Web search service unavailable. Restart Codeberg and retry.') };
}

function validateSearchStatus(value: unknown, enabled: boolean): SearchStatus {
  const input = value as Partial<SearchStatus> | null;
  if (!input || typeof input !== 'object' || !['disabled', 'starting', 'ready', 'error'].includes(input.status ?? '') ||
    (input.message !== undefined && typeof input.message !== 'string') ||
    (input.url !== undefined && typeof input.url !== 'string'))
    throw new Error('Invalid web search service response. Restart Codeberg and retry.');

  if (!enabled && input.status !== 'disabled') throw new Error('Web search service did not stop. Retry.');
  if (input.status === 'ready' && !isManagedEndpoint(input.url))
    throw new Error('Invalid web search service endpoint. Restart Codeberg and retry.');

  return input as SearchStatus;
}

function isManagedEndpoint(value: string | undefined): boolean {
  if (!value) return false;

  try {
    const url = new URL(value);

    return url.protocol === 'http:' && url.hostname === '127.0.0.1' && !url.username && !url.password;
  } catch {
    return false;
  }
}
