import { Components, SubSettings, Toggle } from './learning-controls';

import { KNOWLEDGE_CATEGORIES } from '@agent/core/learning/preferences';
import type { LearningSettings } from '../lib/learning-settings';

import type { LearningSettingsView } from './learning-settings';

const categoryLabels = {
  services: 'Services',
  flows: 'Flows',
  concepts: 'Concepts',
  debugging: 'Debugging',
  procedures: 'Procedures',
};

type KnowledgeSettingsProps = Pick<Parameters<typeof LearningSettingsView>[0], 'settings' | 'onChange'> & {
  locked: boolean;
  set: (key: keyof LearningSettings, value: boolean) => void;
};

export function KnowledgeSettings({ settings, locked, set, onChange }: KnowledgeSettingsProps) {
  return (
    <div className="pb-5">
      <Toggle
        label="Codebase knowledge"
        description="Save findings from confirmed answers and reuse them."
        impact="Background model calls"
        checked={settings.knowledge}
        disabled={locked}
        onChange={(value) => set('knowledge', value)}
      />
      <KnowledgeComponents settings={settings} locked={locked} set={set} onChange={onChange} />
    </div>
  );
}

/* The finer knowledge switches, folded under the parent component. */
function KnowledgeComponents({ settings, locked, set, onChange }: KnowledgeSettingsProps) {
  return (
    <SubSettings count={5}>
      <fieldset disabled={locked || !settings.knowledge} className="min-w-0">
        <legend className="sr-only">Knowledge components</legend>
        <Toggle
          label="Learn from confirmed answers"
          description="Learn when you rate an answer Solved or Mostly correct."
          checked={settings.knowledgeCapture}
          disabled={locked || !settings.knowledge}
          onChange={(value) => set('knowledgeCapture', value)}
          small
        />
        <Toggle
          label="Use knowledge in chats"
          description="Search saved findings. Adds context tokens."
          checked={settings.knowledgeRecall}
          disabled={locked || !settings.knowledge}
          onChange={(value) => set('knowledgeRecall', value)}
          small
        />
        <Toggle
          label="Automatic source refresh"
          description="Recheck findings when their source changes."
          checked={settings.knowledgeRefresh}
          disabled={locked || !settings.knowledge}
          onChange={(value) => set('knowledgeRefresh', value)}
          small
        />
        <Toggle
          label="Daily knowledge consolidation"
          description="One reviewable report a day. Nothing applies until you choose Apply report."
          checked={settings.dreaming}
          disabled={locked || !settings.knowledge}
          onChange={(value) => set('dreaming', value)}
          small
        />
        <KnowledgeCategories locked={locked} settings={settings} onChange={onChange} />
      </fieldset>
    </SubSettings>
  );
}

type KnowledgeCategoriesProps = Pick<
  Parameters<typeof KnowledgeSettings>[0],
  'locked' | 'settings' | 'onChange'
>;

function KnowledgeCategories({ locked, settings, onChange }: KnowledgeCategoriesProps) {
  return (
    <Components label="Knowledge categories" disabled={locked || !settings.knowledge}>
      {KNOWLEDGE_CATEGORIES.map((key) => (
        <Toggle
          key={key}
          label={categoryLabels[key]}
          checked={settings.categories[key]}
          disabled={locked || !settings.knowledge}
          onChange={(value) => onChange({ ...settings, categories: { ...settings.categories, [key]: value } })}
          small
        />
      ))}
    </Components>
  );
}
