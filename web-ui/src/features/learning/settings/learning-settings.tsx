import { LoadingBoundary } from '@/shared/ui/loading';
import { DatasetSettings, HistorySettings } from './learning-datasets';
import { KnowledgeSettings } from '@/features/learning/knowledge/learning-knowledge';
import { CodebaseLearningsSettings } from '@/features/learning/knowledge/learning-codebase';
import { PortableSettings } from '@/features/learning/knowledge/learning-portable';
import { ProfileSettings } from './learning-profile';
import { Toggle } from './learning-controls';
import { useLearningSettingsPanel } from './use-learning-settings';
import { DreamingPanel } from '@/features/learning/knowledge/dreaming';
import { LearningCost } from '@/features/usage/learning-cost';

import type { LearningSettings } from './learning-settings-api';

import { ErrorNotice } from '@/shared/ui/ui';

type LearningSettingsPanelProps = { onSaved?: () => void };

export function LearningSettingsPanel(props: LearningSettingsPanelProps) {
  const state = useLearningSettingsPanel(props);

  return <LearningSettingsPanelView {...state} />;
}

type LearningSettingsPanelViewProps = ReturnType<typeof useLearningSettingsPanel>;

function LearningSettingsPanelView({
  project,
  error,
  settings,
  setRetry,
  busy,
  change,
  saved,
}: LearningSettingsPanelViewProps) {
  return (
    <section className="space-y-6" aria-labelledby="learning-settings-heading">
      <div className="space-y-2">
        <h2 id="learning-settings-heading" className="settings-panel-heading text-lg font-semibold">
          Learning
        </h2>
        <p className="max-w-prose text-sm leading-6 text-muted-foreground">
          What Codeberg remembers and reuses{project ? ` for ${project.name}` : ''}.
        </p>
      </div>
      {settings && <LearningCost settings={settings} />}
      <LearningSettingsError error={error} settings={settings} setRetry={setRetry} />
      <LearningSettingsContent settings={settings} error={error} busy={busy} change={change} />
      {settings && (
        <p role="status" className="min-h-5 text-xs text-muted-foreground">
          {busy
            ? 'Saving…'
            : saved
              ? 'Saved. Applies to new chats and background jobs.'
              : 'Saves automatically for this project.'}
        </p>
      )}
    </section>
  );
}

function LearningSettingsContent({ settings, error, busy, change }: Pick<LearningSettingsPanelViewProps, 'settings' | 'error' | 'busy' | 'change'>) {
  return (
    <LoadingBoundary loading={settings === undefined && !error} label="Loading learning settings…" kind="section">
      {settings === null && (
        <p className="rounded-xl border border-border p-4 text-sm leading-6 text-muted-foreground">
          Learning is off in the launcher. Set CODEBERG_LEARNING_USE=true and restart. Existing data is kept.
        </p>
      )}
      {settings && <LearningSettingsView settings={settings} busy={busy} onChange={(next) => void change(next)} />}
    </LoadingBoundary>
  );
}

type LearningSettingsViewProps = {
  settings: LearningSettings;
  busy: boolean;
  onChange: (settings: LearningSettings) => void;
};

export function LearningSettingsView({ settings, busy, onChange }: LearningSettingsViewProps) {
  const locked = busy || !settings.enabled;
  const set = (key: keyof LearningSettings, value: boolean) => onChange({ ...settings, [key]: value });
  return (
    <div className="space-y-6">
      <div className="rounded-xl border border-border px-4">
        <Toggle
          label="Enable learning"
          description="Pause everything at once. Your choices are kept."
          checked={settings.enabled}
          disabled={busy}
          onChange={(value) => set('enabled', value)}
        />
        <p className="border-t border-border py-3 text-xs leading-5 text-muted-foreground">
          {settings.enabled ? 'Turning a component off keeps its data.' : 'Learning is paused. Existing data is kept.'}{' '}
          A running model request may finish.
        </p>
      </div>
      <div className="divide-y divide-border">
        <ProfileSettings settings={settings} locked={locked} set={set} />
        <KnowledgeSettings settings={settings} locked={locked} set={set} onChange={onChange} />
        <DreamingPanel
          enabled={settings.enabled && settings.knowledge}
          checked={settings.dreaming}
          locked={locked || !settings.knowledge}
          onToggle={(value) => set('dreaming', value)}
        />
        <CodebaseLearningsSettings settings={settings} busy={busy} locked={locked} set={set} />
        <PortableSettings settings={settings} busy={busy} locked={locked} set={set} />
        <HistorySettings settings={settings} locked={locked} set={set} />
        <DatasetSettings settings={settings} locked={locked} set={set} onChange={onChange} />
      </div>
    </div>
  );
}

type LearningSettingsErrorProps = Pick<
  Parameters<typeof LearningSettingsPanelView>[0],
  'error' | 'settings' | 'setRetry'
>;

function LearningSettingsError({ error, settings, setRetry }: LearningSettingsErrorProps) {
  return (
    error &&
    (settings ? (
      <p role="alert" className="text-sm leading-6 text-destructive">
        Could not save learning settings. Your previous choices are restored. {error} Try the switch again.
      </p>
    ) : (
      <ErrorNotice
        title="Could not load learning settings"
        detail={error}
        onRetry={() => setRetry((value) => value + 1)}
      />
    ))
  );
}
