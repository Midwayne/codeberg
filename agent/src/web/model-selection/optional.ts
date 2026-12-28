import type { CatalogModel, JudgeSettings, ModelSelection } from '../../core/model-types.js';
import { object, validEffort } from './catalog.js';

/** An optional model choice (summaries, judge, subagents); null follows another model, including when a saved choice is gone. */
export function resolveOptional(raw: unknown, models: CatalogModel[]): ModelSelection | null {
  const input = object(raw);
  const effort = input?.effort;
  const item = models.find((entry) => entry.key === input?.key);
  if (!item || !validEffort(effort) || !item.efforts.includes(effort)) return null;

  return { key: item.key, effort };
}

/**
 * A role with an on/off switch and an optional model (subagents, judge).
 * Unsaved, it starts at `enabled`; a removed model falls back to the role's default.
 */
export function resolveSwitched(raw: unknown, models: CatalogModel[], enabled: boolean): JudgeSettings {
  const input = object(raw);

  return {
    enabled: typeof input?.enabled === 'boolean' ? input.enabled : enabled,
    model: resolveOptional(input?.model, models),
  };
}
