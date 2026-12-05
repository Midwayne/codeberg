import { readFile } from 'node:fs/promises';

import { ifMissing, writeJsonAtomic } from '../../core/fs.js';
import { mcpConfigFromEnv } from '../../core/mcp/config.js';
import { mcpDisabledFile, parseDisabledMcpStrict } from '../../core/mcp/config/disabled.js';
import type { ExtensionStoreState } from './state.js';

type ToggleInput = { name: string; enabled: boolean };

/** Turns a configured MCP server on or off for one project; its configuration is left as is. */
export function setMcpEnabled(
  state: ExtensionStoreState,
  projectHome: string,
  input: unknown,
  env: NodeJS.ProcessEnv,
): Promise<void> {
  const next = state.writes
    .catch(() => undefined)
    .then(() => writeToggle(state, projectHome, input, env));
  state.writes = next;

  return next;
}

async function writeToggle(
  state: ExtensionStoreState,
  projectHome: string,
  input: unknown,
  env: NodeJS.ProcessEnv,
): Promise<void> {
  const { name, enabled } = toggleInput(input);
  const configured = configuredNames(env);

  if (!configured.has(name)) throw new Error(`No MCP server named ${name} is configured for this project.`);

  const file = mcpDisabledFile(projectHome);
  const disabled = await readDisabled(file);

  if (enabled) disabled.delete(name);
  else disabled.add(name);

  // Names no longer configured are dropped so a server added later under that name starts on.
  const kept = [...disabled].filter((item) => configured.has(item)).sort();

  await writeJsonAtomic(file, { disabled: kept });
  state.revision++;
}

function toggleInput(input: unknown): ToggleInput {
  const body = input as { name?: unknown; enabled?: unknown } | null;

  if (!body || typeof body.enabled !== 'boolean' || typeof body.name !== 'string')
    throw new Error('Choose an MCP server by name and whether it is on.');

  const name = body.name.trim();
  if (!name || name.length > 128) throw new Error('Choose an MCP server by name and whether it is on.');

  return { name, enabled: body.enabled };
}

function configuredNames(env: NodeJS.ProcessEnv): Set<string> {
  const mcp = mcpConfigFromEnv(env);

  if (!mcp.enabled) throw new Error('MCP servers are turned off with CODEBERG_MCP_USE=false.');

  return new Set([...mcp.servers, ...(mcp.disabledServers ?? [])].map(({ name }) => name));
}

/** A missing file turns nothing off; an unreadable one is reported rather than overwritten. */
async function readDisabled(file: string): Promise<Set<string>> {
  const text = await readFile(file, 'utf8').catch(ifMissing(null));
  if (text == null) return new Set();

  try {
    return new Set(parseDisabledMcpStrict(text));
  } catch (error) {
    throw new Error(`${file} is not valid; fix or delete it, then try again. (${String(error)})`);
  }
}
