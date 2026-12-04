import type { LanguageModel } from 'ai';

import { DaemonClient } from '../../core/client.js';
import { createCodebaseStudyRuntime, DEFAULT_STUDY_TOKENS } from '../../core/learning/codebase/runner.js';
import { daemonToolSource } from '../../core/tools/daemon.js';
import { budgetWindow, profileFor } from '../../providers/profiles.js';
import type { ModelSettingsStore } from '../model-selection/settings.js';

type Track = (model: LanguageModel, key: string, spec: string, kind: 'learning') => LanguageModel;

/**
 * Codebase studies run on the learning model, counted as learning usage, with
 * the daemon's read-only code tools for this project. The model is resolved
 * per study, so a change under Models applies to the next one.
 */
export function projectCodebaseStudy(
  daemonUrl: string,
  settings: Pick<ModelSettingsStore, 'current'>,
  resolve: (spec: string) => LanguageModel,
  track: Track,
  env: NodeJS.ProcessEnv = process.env,
) {
  const daemon = new DaemonClient(daemonUrl);

  return createCodebaseStudyRuntime({
    model: async () => {
      const { learning, models } = await settings.current();
      const selected = models?.find((entry) => entry.key === learning.key);
      const spec = selected?.model ?? learning.key;
      if (!spec) return undefined;

      // The same working window background learning uses: the catalog's, else the one inferred from the spec.
      const profile = profileFor(spec, env);
      const contextWindow = budgetWindow({ ...profile, contextWindow: selected?.contextWindow ?? profile.contextWindow });

      return { model: track(resolve(spec), learning.key, spec, 'learning'), spec, reasoning: learning.effort, contextWindow };
    },
    tools: async () => daemonToolSource({ daemon }).tools(),
    budget: studyTokens(env.CODEBERG_CODEBASE_STUDY_TOKENS),
  });
}

/** `CODEBERG_CODEBASE_STUDY_TOKENS`, between 1,024 and 131,072; unset uses the default. */
export function studyTokens(value: string | undefined): number {
  const parsed = Number.parseInt(value ?? '', 10);
  if (!Number.isFinite(parsed)) return DEFAULT_STUDY_TOKENS;

  return Math.min(131_072, Math.max(1024, parsed));
}
