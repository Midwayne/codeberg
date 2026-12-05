import type { LearningServiceState } from './state.js';

const EVERY_FEW_MINUTES = 'Codeberg tries again every few minutes.';

const STEPS: Record<string, { label: string; retry: string }> = {
  refresh_scan_failed: {
    label: 'Checking saved knowledge against the code failed',
    retry: EVERY_FEW_MINUTES,
  },
  dreaming_schedule_failed: {
    label: 'Scheduling daily knowledge consolidation failed',
    retry: EVERY_FEW_MINUTES,
  },
  portable_schedule_failed: {
    label: 'Updating the memory pack for other agents failed',
    retry: EVERY_FEW_MINUTES,
  },
  evaluation_refresh_failed: { label: 'Scheduling evaluations failed', retry: EVERY_FEW_MINUTES },
  outage_recovery_failed: {
    label: 'Retrying learning jobs after an outage failed',
    retry: EVERY_FEW_MINUTES,
  },
  codebase_study_failed: {
    label: 'Checking whether the codebase needs a new study failed',
    retry: EVERY_FEW_MINUTES,
  },
  watcher_update_failed: {
    label: 'Watching cited files for changes failed',
    retry: 'Codeberg tries again when knowledge or learning settings change, and at restart.',
  },
};

export const SETTINGS_RESET_MESSAGE =
  'Learning settings could not be read, so learning was paused and your choices were reset to defaults. The unreadable file is kept beside it as settings.json.corrupt-…. Review the switches above and turn learning back on.';

/** Plain-language problems with background learning; each clears once its cause is resolved. */
export function learningProblems(state: LearningServiceState): string[] {
  const steps = [...state.problems].map(([name, error]) => {
    const step = STEPS[name] ?? {
      label: 'A background learning step failed',
      retry: EVERY_FEW_MINUTES,
    };

    return `${step.label}: ${error}. ${step.retry}`;
  });

  return [...(state.settingsStore.recoveredFromCorrupt ? [SETTINGS_RESET_MESSAGE] : []), ...steps];
}
