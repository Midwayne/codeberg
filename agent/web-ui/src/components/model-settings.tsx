import { LoadingBoundary } from './loading';
import { useModelSettingsPanel, type Choices } from '../lib/use-model-settings';
import { DecisionSettings } from './decision-settings';
import { JudgeSettings } from './judge-settings';
import { SummarySettings } from './summary-settings';
import { SubagentSettings } from './subagent-settings';
import type { DecisionModel } from '@agent/core/decisions/types.js';
import { X } from 'lucide-react';

import { Dialog, IconButton, Select } from './ui';
import { ModelSettingsActions, ModelSettingsError } from './model-settings-actions';

import { selectModel, type CatalogModel, type ModelSelection } from '../lib/models';
import { ModelOptions, modelName } from './model-options';
import { ModelGroup, ModelRole } from './model-role';

type ModelSettingsPanelProps = { onClose: () => void; onSaved: () => void };

export function ModelSettingsPanel(props: ModelSettingsPanelProps) {
  const state = useModelSettingsPanel(props);

  return <ModelSettingsPanelView {...state} />;
}

type ModelSettingsPanelViewProps = ReturnType<typeof useModelSettingsPanel>;

function ModelSettingsPanelView({
  onClose,
  save,
  closeRef,
  draft,
  settings,
  setDraft,
  error,
  setAttempt,
  saving,
}: ModelSettingsPanelViewProps) {
  return (
    <Dialog
      motion="anchored"
      label="Model settings"
      onClose={onClose}
      className="fixed inset-auto top-20 right-4 m-0 md:top-14 max-h-[calc(100dvh-6rem)] w-[28rem] bg-background"
    >
      <form
        className="flex max-h-[calc(100dvh-6rem)] flex-col p-5"
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <div className="mb-5 flex shrink-0 items-center justify-between gap-3">
          <h2 className="model-panel-title">Models</h2>
          <IconButton ref={closeRef} onClick={onClose} aria-label="Close model settings">
            <X className="size-4" />
          </IconButton>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto">
          <LoadingBoundary loading={!draft && !error} label="Loading models…" kind="form">
            {draft && settings && <ModelSettingsForm models={settings.models} decisionModels={settings.decisionModels} value={draft} onChange={setDraft} />}
            <ModelSettingsError error={error} draft={draft} save={save} setAttempt={setAttempt} />
          </LoadingBoundary>
        </div>
        <ModelSettingsActions onClose={onClose} draft={draft} saving={saving} />
      </form>
    </Dialog>
  );
}

type ModelSettingsFormProps = {
  models: readonly CatalogModel[];
  decisionModels?: readonly DecisionModel[];
  value: Choices;
  onChange: (value: Choices) => void;
};

export function ModelSettingsForm({ models, decisionModels = [], value, onChange }: ModelSettingsFormProps) {
  const name = (selection?: ModelSelection | null) => {
    const entry = selection && models.find((model) => model.key === selection.key);

    return entry ? modelName(entry, models) : undefined;
  };

  return (
    <div>
      <ModelGroup caption="Defaults">
        <ChoiceFields label="Chat" caption="Answers questions and picks tools." prefix="chat" models={models}
          value={value.chat} onChange={(chat) => onChange({ ...value, chat })} />
        <ChoiceFields label="Learning" caption="Background knowledge work and evaluations." prefix="learning"
          models={models} value={value.learning} onChange={(learning) => onChange({ ...value, learning })} />
      </ModelGroup>

      <ModelGroup caption="Helpers">
        <SummarySettings models={models} value={value.summary} follows={name(value.chat)}
          onChange={(summary) => onChange({ ...value, summary })} />
        <SubagentSettings models={models} value={value.subagents} follows={name(value.summary ?? value.chat)}
          onChange={(subagents) => onChange({ ...value, subagents })} />
        <JudgeSettings models={models} value={value.judge} chat={value.chat.key} follows={name(value.chat)}
          onChange={(judge) => onChange({ ...value, judge })} />
        <DecisionSettings models={decisionModels} value={value.decisions}
          onChange={(decisions) => onChange({ ...value, decisions })} />
      </ModelGroup>

      <p className="model-panel-note">Changes apply to the next message or background job.</p>
    </div>
  );
}

const compact = new Intl.NumberFormat('en', { notation: 'compact' });

type ChoiceFieldsProps = {
  label: string;
  caption: string;
  prefix: string;
  models: readonly CatalogModel[];
  value: ModelSelection;
  onChange: (value: ModelSelection) => void;
};

function ChoiceFields({ label, caption, prefix, models, value, onChange }: ChoiceFieldsProps) {
  const selected = models.find((entry) => entry.key === value.key);
  const context = selected && ` ${compact.format(selected.contextWindow)} context.`;

  return (
    <ModelRole label={label} caption={<>{caption}{context}</>}>
      <label htmlFor={`${prefix}-model`} className="sr-only">Model</label>
      <Select field id={`${prefix}-model`} value={value.key}
        onChange={(event) => onChange(selectModel(value, event.currentTarget.value, models))}>
        <ModelOptions models={models} />
      </Select>

      <label htmlFor={`${prefix}-effort`} className="sr-only">Effort</label>
      <Select field id={`${prefix}-effort`} value={value.effort}
        onChange={(event) => onChange({ ...value, effort: event.currentTarget.value as ModelSelection['effort'] })}>
        {selected?.efforts.map((effort) => <option key={effort} value={effort}>{effort}</option>)}
      </Select>
    </ModelRole>
  );
}
