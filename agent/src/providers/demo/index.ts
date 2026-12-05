import { envEnabled } from '../../core/env-flag.js';
import type { ModelProvider } from '../registry.js';
import { demoModel } from './model.js';

/**
 * The `demo` provider: a scripted model for developing the UI without an API
 * key. Registered only when CODEBERG_DEMO_AGENT is on (`make demo` sets it).
 */
export function demoProvider(): ModelProvider {
  return { name: 'demo', model: (id) => demoModel(id) };
}

export function demoAgentEnabled(env: NodeJS.ProcessEnv): boolean {
  return envEnabled(env.CODEBERG_DEMO_AGENT);
}
