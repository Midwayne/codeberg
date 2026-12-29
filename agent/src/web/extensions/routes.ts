import { join } from 'node:path';
import type { IncomingMessage, ServerResponse } from 'node:http';
import { discoverSkills } from '../../core/context/skills.js';
import { mcpConfigFromEnv } from '../../core/mcp/config.js';
import { readJson, sendJson, sendText } from '../http.js';
import { responseAbortSignal } from '../response-abort.js';
import { previewSkillFiles } from './preview.js';
import type { ExtensionStoreState } from './state.js';
import { setEnabled } from './toggle.js';
import { add } from './writing.js';
import { errorMessage } from '../../core/errors.js';

export async function route(
  state: ExtensionStoreState,
  req: IncomingMessage,
  res: ServerResponse,
  env: NodeJS.ProcessEnv,
) {
  if (new URL(req.url ?? '/', 'http://localhost').pathname === '/api/extensions/skills/preview') {
    if (req.method !== 'POST') return sendText(res, 405, 'method not allowed');

    if (!req.headers['content-type']?.startsWith('application/json'))
      return sendText(res, 415, 'application/json required');

    try {
      return sendJson(res, 200, { files: previewSkillFiles(await readJson(req)) });
    } catch (error) {
      return sendText(
        res,
        400,
        errorMessage(error, 'Could not preview skill files'),
      );
    }
  }

  if (req.method === 'GET') {
    const signal = responseAbortSignal(res);
    try {
      const listing = await listExtensions(state, env, signal);
      if (!signal.aborted) sendJson(res, 200, listing);
    } catch (error) {
      if (!signal.aborted) throw error;
    }

    return;
  }

  if (req.method !== 'POST' && req.method !== 'PATCH') return sendText(res, 405, 'method not allowed');

  if (!req.headers['content-type']?.startsWith('application/json'))
    return sendText(res, 415, 'application/json required');

  return req.method === 'PATCH' ? toggle(state, req, res, env) : addExtension(state, req, res, env);
}

async function addExtension(
  state: ExtensionStoreState,
  req: IncomingMessage,
  res: ServerResponse,
  env: NodeJS.ProcessEnv,
) {
  try {
    await add(state, env.CODEBERG_PROJECT_HOME!, await readJson(req), env);

    return sendJson(res, 201, { ok: true });
  } catch (error) {
    return sendText(res, 400, errorMessage(error, 'Could not add extension'));
  }
}

/** PATCH `{ kind, name, enabled }` turns a configured MCP server (the default) or skill on or off for this project. */
async function toggle(
  state: ExtensionStoreState,
  req: IncomingMessage,
  res: ServerResponse,
  env: NodeJS.ProcessEnv,
) {
  try {
    await setEnabled(state, env.CODEBERG_PROJECT_HOME!, await readJson(req), env);

    return sendJson(res, 200, { ok: true });
  } catch (error) {
    return sendText(res, 400, errorMessage(error, 'Could not change the setting'));
  }
}

async function listExtensions(state: ExtensionStoreState, env: NodeJS.ProcessEnv, signal: AbortSignal) {
  signal.throwIfAborted();

  const mcp = mcpConfigFromEnv(env);
  const skills = await discoverSkills({ env, signal, includeDisabled: true });

  return {
    mcpEnabled: mcp.enabled,
    mcps: [...mcp.servers, ...(mcp.disabledServers ?? [])].map(({ name, kind }) => ({
      name,
      kind,
      enabled: !mcp.disabledServers?.some((server) => server.name === name),
      scope: mcpScope(mcp.sources.get(name), state.home, env.CODEBERG_PROJECT_HOME),
    })),
    skills: skills.map(({ name, description, file, disabled }) => ({
      name,
      description,
      enabled: !disabled,
      scope: env.CODEBERG_PROJECT_HOME && file.startsWith(`${env.CODEBERG_PROJECT_HOME}/`) ? 'project' : 'global',
    })),
    warnings: mcp.warnings,
  };
}

function mcpScope(file: string | undefined, home: string, projectHome?: string) {
  // Only the built-in database server has no source file.
  if (!file || (projectHome && file === join(projectHome, 'mcp.json'))) return 'project';

  return file === join(home, 'mcp.json') ? 'global' : 'repository';
}
