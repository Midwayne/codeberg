import { Select } from '@/shared/ui/ui';

import { selectModel, type CatalogModel, type ModelSelection } from './models';
import { ModelOptions } from './model-options';

type OptionalModelProps = {
  id: string;
  models: readonly CatalogModel[];
  value?: ModelSelection | null;
  /** Label of the empty choice, e.g. "Same as chat". */
  fallback: string;
  /** Name of the model the empty choice resolves to, shown beside it. */
  follows?: string;
  disabled?: boolean;
  onChange: (value: ModelSelection | null) => void;
};

/** A model picker whose empty choice follows another model, plus its effort once chosen. */
export function OptionalModel({ id, models, value, fallback, follows, disabled = false, onChange }: OptionalModelProps) {
  const selected = models.find((entry) => entry.key === value?.key);
  const current: ModelSelection = value ?? { key: '', effort: 'provider-default' };

  return (
    <>
      <label htmlFor={`${id}-model`} className="sr-only">
        Model
      </label>
      <Select
        field
        id={`${id}-model`}
        value={value?.key ?? ''}
        disabled={disabled}
        onChange={(event) => {
          const key = event.currentTarget.value;

          onChange(key ? selectModel(current, key, models) : null);
        }}
      >
        <option value="">{follows ? `${fallback} · ${follows}` : fallback}</option>
        <ModelOptions models={models} />
      </Select>
      <OptionalEffort
        id={id}
        value={value && selected ? value : null}
        efforts={selected?.efforts ?? []}
        disabled={disabled}
        onChange={onChange}
      />
    </>
  );
}

type OptionalEffortProps = {
  id: string;
  /** Null while the model follows another one; the effort follows it too. */
  value: ModelSelection | null;
  efforts: readonly ModelSelection['effort'][];
  disabled: boolean;
  onChange: (value: ModelSelection) => void;
};

/** Effort for the chosen model; shown disabled while the model follows another one. */
function OptionalEffort({ id, value, efforts, disabled, onChange }: OptionalEffortProps) {
  const hint = `${id}-effort-hint`;

  return (
    <>
      <label htmlFor={`${id}-effort`} className="sr-only">
        Effort
      </label>
      <Select
        field
        id={`${id}-effort`}
        value={value?.effort ?? ''}
        disabled={disabled || !value}
        aria-describedby={value ? undefined : hint}
        onChange={(event) => {
          if (value) onChange({ ...value, effort: event.currentTarget.value as ModelSelection['effort'] });
        }}
      >
        {value
          ? efforts.map((effort) => <option key={effort} value={effort}>{effort}</option>)
          : <option value="">Same</option>}
      </Select>
      {!value && <p id={hint} className="sr-only">Pick a model above to choose its effort.</p>}
    </>
  );
}
