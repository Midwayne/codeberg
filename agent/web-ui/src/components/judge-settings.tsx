import type { JudgeSettings as Settings } from '@agent/core/model-types.js';

import { ModelRole } from './model-role';
import { OptionalModel } from './optional-model';

import type { CatalogModel } from '../lib/models';

type JudgeSettingsProps = {
  models: readonly CatalogModel[];
  value: Settings;
  /** The chat model's catalog key: the model being judged. */
  chat: string;
  /** The chat model's name, which an unset judge follows. */
  follows?: string;
  onChange: (value: Settings) => void;
};

/** Whether a model scores automatic evaluations of the chat model, and which one. */
export function JudgeSettings({ models, value: settings, chat, follows, onChange }: JudgeSettingsProps) {
  const wire = (key: string | undefined) => models.find((model) => model.key === key)?.model ?? key;
  const selfGraded = settings.enabled && (!settings.model || wire(settings.model.key) === wire(chat));

  return (
    <ModelRole
      label="Evaluation judge"
      caption="Scores automatic evaluations, one call per rubric."
      toggle={{ checked: settings.enabled, onChange: (enabled) => onChange({ ...settings, enabled }) }}
      notice={selfGraded && 'The chat model is judging its own answers, so scores are marked self-graded. A different, stronger model gives an independent check.'}
      details={
        <p>
          Choose a model at least as capable as the chat model; models tend to favor their own
          output. Off, evaluations use only exact and format checks against the reviewed answer.
          Applies to the next evaluation.
        </p>
      }
    >
      <OptionalModel
        id="judge"
        models={models}
        value={settings.model}
        fallback="Same as chat"
        follows={follows}
        disabled={!settings.enabled}
        onChange={(model) => onChange({ ...settings, model })}
      />
    </ModelRole>
  );
}
