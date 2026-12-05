import { join } from 'node:path';

import { isRecord } from '../../record.js';

/** Per-project list of configured MCP servers the user turned off. */
export const MCP_DISABLED_FILE = 'mcp-disabled.json';

export function mcpDisabledFile(projectHome: string): string {
  return join(projectHome, MCP_DISABLED_FILE);
}

/** Names in the file's `disabled` array; throws when the file is not that shape. */
export function parseDisabledMcpStrict(text: string): string[] {
  const parsed: unknown = JSON.parse(text);

  if (!isRecord(parsed) || !Array.isArray(parsed.disabled))
    throw new Error('expected an object with a "disabled" array');

  return parsed.disabled.filter((name): name is string => typeof name === 'string');
}

/** Lenient read for loading config: a missing or invalid file turns nothing off. */
export function parseDisabledMcp(text: string | null): string[] {
  if (text == null) return [];

  try {
    return parseDisabledMcpStrict(text);
  } catch {
    return [];
  }
}
