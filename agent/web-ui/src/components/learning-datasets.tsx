import { Components, SubSettings, Toggle } from './learning-controls';

import { DATASET_KINDS } from '@agent/core/learning/preferences';
import type { LearningSettings } from '../lib/learning-settings';
import { KIND_LABELS } from '../lib/training';

import type { LearningSettingsView } from './learning-settings';

type HistorySettingsProps = Pick<Parameters<typeof LearningSettingsView>[0], 'settings'> & {
  locked: boolean;
  set: (key: keyof LearningSettings, value: boolean) => void;
};

export function HistorySettings({ settings, locked, set }: HistorySettingsProps) {
  return (
    <div className="py-5">
      <Toggle
        label="Learning history"
        description="Keep past investigations as local context."
        impact="No model calls to record"
        checked={settings.history}
        disabled={locked}
        onChange={(value) => set('history', value)}
      />
      <SubSettings count={2}>
        <Toggle
          label="Record chats and feedback"
          description="Save answers, tool results, and ratings locally."
          checked={settings.historyCapture}
          disabled={locked || !settings.history}
          onChange={(value) => set('historyCapture', value)}
          small
        />
        <Toggle
          label="Use history in chats"
          description="Search earlier attempts. Adds context tokens."
          checked={settings.historyRecall}
          disabled={locked || !settings.history}
          onChange={(value) => set('historyRecall', value)}
          small
        />
      </SubSettings>
      {(!settings.history || !settings.historyCapture) && (
        <p className="pl-4 text-xs leading-5 text-muted-foreground sm:pl-5">
          Knowledge and dataset capture need recorded history.
        </p>
      )}
    </div>
  );
}

type DatasetSettingsProps = Pick<Parameters<typeof LearningSettingsView>[0], 'settings' | 'onChange'> & {
  locked: boolean;
  set: (key: keyof LearningSettings, value: boolean) => void;
};

export function DatasetSettings({ settings, locked, set, onChange }: DatasetSettingsProps) {
  return (
    <div className="pt-5">
      <Toggle
        label="Dataset capture"
        description="Turn recorded answers into reviewable examples."
        impact="No model calls"
        checked={settings.datasets}
        disabled={locked}
        onChange={(value) => set('datasets', value)}
      />
      <SubSettings count={3}>
        <fieldset disabled={locked || !settings.datasets} className="min-w-0">
          <legend className="sr-only">Dataset components</legend>
          <Toggle
            label="Training review"
            description="Approve reviewed examples for training exports."
            checked={settings.training}
            disabled={locked || !settings.datasets}
            onChange={(value) => set('training', value)}
            small
          />
          <Toggle
            label="Evaluations"
            description="Run checked test cases with the chat model. Uses tokens."
            checked={settings.evals}
            disabled={locked || !settings.datasets}
            onChange={(value) => set('evals', value)}
            small
          />
          <Components label="Example types" disabled={locked || !settings.datasets}>
            {DATASET_KINDS.map((key) => (
              <Toggle
                key={key}
                label={KIND_LABELS[key]}
                checked={settings.kinds[key]}
                disabled={locked || !settings.datasets}
                onChange={(value) => onChange({ ...settings, kinds: { ...settings.kinds, [key]: value } })}
                small
              />
            ))}
          </Components>
        </fieldset>
      </SubSettings>
    </div>
  );
}
