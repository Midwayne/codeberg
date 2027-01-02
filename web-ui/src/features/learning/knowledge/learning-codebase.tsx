import { actionClass } from '@/shared/ui/button-styles';
import { Toggle } from '@/features/learning/settings/learning-controls';

import type { LearningSettings } from '@/features/learning/settings/learning-settings-api';
import { codebaseStatusText } from './codebase-learnings';
import { useCodebaseLearnings } from './use-codebase-learnings';

type CodebaseLearningsProps = {
  settings: LearningSettings;
  busy: boolean;
  locked: boolean;
  set: (key: keyof LearningSettings, value: boolean) => void;
};

/** Opt-in study of the code before questions arrive; separate from knowledge, which learns from rated answers. */
export function CodebaseLearningsSettings({ settings, busy, locked, set }: CodebaseLearningsProps) {
  const active = settings.enabled && settings.codebaseLearnings;

  // Refetch once each save finishes; a request during the save would see the old settings.
  const revision = busy ? undefined : JSON.stringify(settings);

  return (
    <div className="py-5">
      <Toggle
        label="Codebase learnings"
        description="Study the code before you ask, and give chats the notes."
        impact="About 24k output tokens per study · adds chat context"
        details={<>
          <p>Notes cover architecture, where things live, flows, and conventions. Restudied at most daily when the code changes.</p>
          <p>A study explores with up to 16k tokens (CODEBERG_CODEBASE_STUDY_TOKENS), writes up to 8k of notes, and reads files as input.</p>
        </>}
        checked={settings.codebaseLearnings}
        disabled={locked}
        onChange={(value) => set('codebaseLearnings', value)}
      />
      {active && <CodebaseStudyPanel revision={revision} />}
    </div>
  );
}

function CodebaseStudyPanel({ revision }: { revision?: string }) {
  const { status, error, study } = useCodebaseLearnings(revision);
  const studying = status?.status === 'studying';

  return (
    <div className="space-y-3 pl-4 sm:pl-5">
      {error && <p role="alert" className="text-sm text-destructive">{error}</p>}
      {status && (
        <p role="status" className="text-sm leading-6 text-muted-foreground">
          {codebaseStatusText(status)}
        </p>
      )}
      {status?.available && (
        <button type="button" className={actionClass} disabled={studying} onClick={() => void study()}>
          {studying ? 'Studying…' : 'Study now'}
        </button>
      )}
      {status?.notes && (
        <details className="rounded-lg border border-border p-3 text-sm">
          <summary className="cursor-pointer">Read the notes chats receive</summary>
          <pre className="mt-3 max-h-96 overflow-auto whitespace-pre-wrap text-xs leading-5">{status.notes}</pre>
        </details>
      )}
    </div>
  );
}
