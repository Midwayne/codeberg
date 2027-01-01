import { dirname } from 'node:path';
import type { McpInterpolateContext, McpServer } from '../types.js';
import { parseMcpJson } from './parse.js';

interface MergeTarget {
  merged: Record<string, McpServer>;
  sources: Map<string, string>;
  warnings: string[];
}

function workspaceForConfig(configPath: string, fallback: string): string {
  const dir = dirname(configPath);
  const parent = dirname(dir);
  const base = dir.split(/[/\\]/).pop();
  if (base === '.cursor' || base === '.codeberg') return parent;

  return fallback;
}

export function loadMcpFile(
  file: string,
  env: NodeJS.ProcessEnv,
  userHome: string,
  fallbackWorkspace: string,
  readFile: (path: string) => string | null,
  { merged, sources, warnings }: MergeTarget,
): void {
  const text = readFile(file);
  if (text == null) {
    warnings.push(`${file}: not readable`);
    return;
  }

  const ctx: McpInterpolateContext = {
    env,
    workspaceFolder: workspaceForConfig(file, fallbackWorkspace),
    userHome,
  };

  const parsed = parseMcpJson(text, ctx, { configDir: dirname(file), readFile });
  for (const w of parsed.warnings) {
    warnings.push(`${file}: ${w}`);
  }

  for (const server of parsed.servers) {
    sources.set(server.name, file);

    merged[server.name] =
      server.kind === 'stdio' && env.CODEBERG_PROJECT_HOME && !server.cwd
        ? { ...server, cwd: fallbackWorkspace }
        : server;
  }
}
