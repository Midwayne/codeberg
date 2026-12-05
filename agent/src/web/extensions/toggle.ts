import { readFile } from 'node:fs/promises';

import { discoverSkills } from '../../core/context/skills.js';
import { disabledNamesFile, parseDisabledNamesStrict, type DisabledKind } from '../../core/disabled-names.js';
import { ifMissing, writeJsonAtomic } from '../../core/fs.js';
import { mcpConfigFromEnv } from '../../core/mcp/config.js';
import type { ExtensionStoreState } from './state.js';

type ToggleInput = { kind: DisabledKind; name: string; enabled: boolean };

const KINDS: Record<string, DisabledKind> = { mcp: 'mcp', skill: 'skills' };

const LABELS: Record<DisabledKind, string> = { mcp: 'MCP server', skills: 'skill' };

/** Turns a configured MCP server (the default kind) or skill on or off for one project; its definition is left as is. */
export function setEnabled(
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
  const { kind, name, enabled } = toggleInput(input);
  const configured = kind === 'mcp' ? configuredServers(env) : await configuredSkills(env);

  if (!configured.has(name)) throw new Error(`No ${LABELS[kind]} named ${name} is configured for this project.`);

  const file = disabledNamesFile(projectHome, kind);
  const disabled = await readDisabled(file);

  if (enabled) disabled.delete(name);
  else disabled.add(name);

  // Names no longer configured are dropped so one added later under that name starts on.
  const kept = [...disabled].filter((item) => configured.has(item)).sort();

  await writeJsonAtomic(file, { disabled: kept });
  state.revision++;
}

/** A missing kind means an MCP server; the name only has to match a configured one, so it has no length cap. */
function toggleInput(input: unknown): ToggleInput {
  const body = input as { kind?: unknown; name?: unknown; enabled?: unknown } | null;
  const requested = body?.kind ?? 'mcp';
  const kind = typeof requested === 'string' && Object.hasOwn(KINDS, requested) ? KINDS[requested] : undefined;

  if (!kind) throw new Error('Choose kind "mcp" or "skill".');

  const invalid = `Choose a ${LABELS[kind]} by name and whether it is on.`;

  if (!body || typeof body.enabled !== 'boolean' || typeof body.name !== 'string') throw new Error(invalid);

  const name = body.name.trim();
  if (!name) throw new Error(invalid);

  return { kind, name, enabled: body.enabled };
}

function configuredServers(env: NodeJS.ProcessEnv): Set<string> {
  const mcp = mcpConfigFromEnv(env);

  if (!mcp.enabled) throw new Error('MCP servers are turned off with CODEBERG_MCP_USE=false.');

  return new Set([...mcp.servers, ...(mcp.disabledServers ?? [])].map(({ name }) => name));
}

async function configuredSkills(env: NodeJS.ProcessEnv): Promise<Set<string>> {
  const skills = await discoverSkills({ env, includeDisabled: true });

  return new Set(skills.map(({ name }) => name));
}

/** A missing file turns nothing off; an unreadable one is reported rather than overwritten. */
async function readDisabled(file: string): Promise<Set<string>> {
  const text = await readFile(file, 'utf8').catch(ifMissing(null));
  if (text == null) return new Set();

  try {
    return new Set(parseDisabledNamesStrict(text));
  } catch (error) {
    throw new Error(`${file} is not valid; fix or delete it, then try again. (${String(error)})`);
  }
}
