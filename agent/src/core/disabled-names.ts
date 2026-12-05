import { join } from 'node:path';

import { isRecord } from './record.js';

/** What a project can turn off without removing its definition. */
export type DisabledKind = 'mcp' | 'skills';

/** Per-project list of configured MCP servers or skills the user turned off. */
export function disabledNamesFile(projectHome: string, kind: DisabledKind): string {
  return join(projectHome, `${kind}-disabled.json`);
}

/** Names in the file's `disabled` array; throws when the file is not that shape. */
export function parseDisabledNamesStrict(text: string): string[] {
  const parsed: unknown = JSON.parse(text);

  if (!isRecord(parsed) || !Array.isArray(parsed.disabled))
    throw new Error('expected an object with a "disabled" array');

  return parsed.disabled.filter((name): name is string => typeof name === 'string');
}

/** Lenient read for loading: a missing or invalid file turns nothing off. */
export function parseDisabledNames(text: string | null): string[] {
  if (text == null) return [];

  try {
    return parseDisabledNamesStrict(text);
  } catch {
    return [];
  }
}
