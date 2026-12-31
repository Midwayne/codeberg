/** Launcher update states, shared by the browser server and the web UI. */
export const UPDATE_STATES = [
  'unsupported',
  'idle',
  'checking',
  'current',
  'available',
  'downloading',
  'ready',
  'error',
] as const;

export type UpdateState = (typeof UPDATE_STATES)[number];

/**
 * What the launcher knows about updates. `automatic` installs download and
 * apply updates themselves; others show `command` for a manual update.
 */
export interface UpdateStatus {
  state: UpdateState;
  current: string;
  latest?: string;
  /** Download progress between 0 and 1. */
  progress?: number;
  automatic: boolean;
  notesUrl?: string;
  command?: string;
  message?: string;
  checkedAt?: string;
  /** While an update is ready: a check is running. */
  checking?: boolean;
  /** While an update is ready: a newer release downloading to replace it. */
  next?: string;
}

const RELEASE_NOTES = 'https://github.com/Midwayne/codeberg/releases/tag/';

const OPTIONAL_STRINGS = ['latest', 'command', 'message', 'checkedAt', 'next'] as const;

export function isUpdateStatus(value: unknown): value is UpdateStatus {
  const input = value as Partial<Record<keyof UpdateStatus, unknown>> | null;
  if (!input || typeof input !== 'object') return false;

  if (!UPDATE_STATES.includes(input.state as UpdateState)) return false;

  if (typeof input.current !== 'string' || typeof input.automatic !== 'boolean') return false;

  if (input.progress !== undefined && (typeof input.progress !== 'number' || input.progress < 0 || input.progress > 1))
    return false;

  // Release notes open in a new tab, so only this project's release pages are accepted.
  if (input.notesUrl !== undefined && (typeof input.notesUrl !== 'string' || !input.notesUrl.startsWith(RELEASE_NOTES)))
    return false;

  if (input.checking !== undefined && typeof input.checking !== 'boolean') return false;

  return OPTIONAL_STRINGS.every((key) => input[key] === undefined || typeof input[key] === 'string');
}

const PUBLIC_FIELDS = new Set<string>([
  'state', 'current', 'automatic', 'progress', 'notesUrl', 'checking',
  ...OPTIONAL_STRINGS,
] satisfies (keyof UpdateStatus)[]);

/** New launcher diagnostics remain private until the browser contract includes them. */
export function publicUpdateStatus(value: unknown): UpdateStatus | undefined {
  if (!value || typeof value !== 'object') return undefined;

  const fields = Object.entries(value).filter(([key]) => PUBLIC_FIELDS.has(key));
  const status = Object.fromEntries(fields);

  return isUpdateStatus(status) ? status : undefined;
}
