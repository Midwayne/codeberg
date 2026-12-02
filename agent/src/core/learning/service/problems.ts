import type { LearningServiceState } from './state.js';

const STEP_LABELS: Record<string, string> = {
  refresh_scan_failed: 'Checking saved knowledge against the code failed',
  dreaming_schedule_failed: 'Scheduling daily knowledge consolidation failed',
  portable_schedule_failed: 'Updating the memory pack for other agents failed',
  evaluation_refresh_failed: 'Scheduling evaluations failed',
  outage_recovery_failed: 'Retrying learning jobs after an outage failed',
  watcher_update_failed: 'Watching cited files for changes failed',
};

export const SETTINGS_RESET_MESSAGE =
  'Learning settings could not be read, so learning was paused and your choices were reset to defaults. The unreadable file is kept beside it as settings.json.corrupt-…. Review the switches above and turn learning back on.';

/** Plain-language problems for Saved memory; each clears once its cause is resolved. */
export function learningProblems(state: LearningServiceState): string[] {
  const steps = [...state.problems].map(
    ([name, error]) =>
      `${STEP_LABELS[name] ?? 'A background learning step failed'}: ${error}. Codeberg tries again every few minutes.`,
  );

  return [...(state.settingsStore.recoveredFromCorrupt ? [SETTINGS_RESET_MESSAGE] : []), ...steps];
}
