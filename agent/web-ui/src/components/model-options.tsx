/** What a dropdown needs to list a model; catalog and decision models both fit. */
export type ListedModel = { key: string; model: string; provider: string; label: string };

type ModelOptionsProps<T extends ListedModel> = {
  models: readonly T[];
  /** A short note after a model's name, such as why it does not fit. */
  note?: (model: T) => string | undefined;
  /** Whether a model cannot be chosen right now. */
  disabled?: (model: T) => boolean;
};

/** Model <option>s grouped under a caption per provider, named by label alone where that is unambiguous. */
export function ModelOptions<T extends ListedModel>({ models, note, disabled }: ModelOptionsProps<T>) {
  return byProvider(models).map(([provider, entries]) => (
    <optgroup key={provider} label={provider}>
      {entries.map((model) => {
        const name = modelName(model, models);
        const extra = note?.(model);

        return (
          <option key={model.key} value={model.key} disabled={disabled?.(model) ?? false}>
            {extra ? `${name} · ${extra}` : name}
          </option>
        );
      })}
    </optgroup>
  ));
}

/** Providers in the order the catalog first lists them, each with its models. */
function byProvider<T extends ListedModel>(models: readonly T[]): [string, T[]][] {
  const groups = new Map<string, T[]>();

  for (const model of models) {
    const group = groups.get(model.provider);

    if (group) group.push(model);
    else groups.set(model.provider, [model]);
  }

  return [...groups];
}

/** The label, the catalog key's suffix when it differs from the wire name, and the provider when another shares the label. */
export function modelName(model: ListedModel, models: readonly ListedModel[]): string {
  const suffix = model.key !== model.model ? ` (${model.key.slice(model.provider.length + 1)})` : '';
  const shared = models.some((other) => other.label === model.label && other.provider !== model.provider);

  return `${model.label}${suffix}${shared ? ` · ${model.provider}` : ''}`;
}
