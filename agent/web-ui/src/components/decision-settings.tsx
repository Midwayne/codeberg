import type { DecisionModel } from '@agent/core/decisions/types.js';

import { ModelOptions } from './model-options';
import { ModelRole } from './model-role';
import { Select } from './ui';

type DecisionSettingsProps = {
  models: readonly DecisionModel[];
  value?: string | null;
  onChange: (value: string | null) => void;
};

export function DecisionSettings({ models, value, onChange }: DecisionSettingsProps) {
  return (
    <ModelRole
      label="Decisions API"
      caption="A cheaper model for small, bounded choices."
      single
      notice={!models.length && <>
        Add decision_models in models.yml and set the provider API key, then restart Codeberg.{' '}
        <a href="/docs/models#use-a-decisions-api">Setup guide</a>
      </>}
      details={
        <p>
          Adds a decide tool the agent can use to choose files, score relevance, or check evidence.
          Chat and learning keep their selected models. Decision calls have separate provider costs.
        </p>
      }
    >
      <label htmlFor="decisions-model" className="sr-only">Model</label>
      <Select field id="decisions-model" value={value ?? ''}
        onChange={(event) => onChange(event.currentTarget.value || null)}>
        <option value="">Off</option>
        <ModelOptions models={models.map((model) => ({ ...model, model: model.key }))} />
      </Select>
    </ModelRole>
  );
}
