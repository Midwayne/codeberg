import { DEFAULT_DAEMON_URL } from './client.js';

export interface EntryConfig {
  modelSpec: string;
  subagentModelSpec?: string;
  daemonUrl: string;
}

export function parseEntryArgs(
  argv: string[],
  env: NodeJS.ProcessEnv = process.env,
): EntryConfig | null {
  const rest = argv.slice(2);

  const modelSpec = env.CODEBERG_MODEL ?? rest[0] ?? '';
  const subagentModelSpec = env.CODEBERG_SUBAGENT_MODEL ?? modelSpec;

  if (!modelSpec.includes(':')) {
    return null;
  }

  return {
    modelSpec,
    subagentModelSpec,
    daemonUrl: env.CODEBERG_DAEMON_URL ?? DEFAULT_DAEMON_URL,
  };
}
