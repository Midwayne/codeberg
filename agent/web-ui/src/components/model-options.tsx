/** What a dropdown needs to list a model; catalog and decision models both fit. */
export type ListedModel = { key: string; model: string; provider: string; label: string };

type ModelOptionsProps<T extends ListedModel> = {
  models: readonly T[];
  /** Why a model cannot be chosen right now; undefined when it can. */
  blocked?: (model: T) => string | undefined;
};

/** Model <option>s grouped under a caption per provider, named by label alone where that is unambiguous. */
export function ModelOptions<T extends ListedModel>({ models, blocked }: ModelOptionsProps<T>) {
  return byProvider(models).map(([provider, entries]) => (
    <optgroup key={provider} label={provider}>
      {entries.map((model) => {
        const reason = blocked?.(model);
        const name = modelName(model, models);

        return (
          <option key={model.key} value={model.key} disabled={Boolean(reason)}>
            {reason ? `${name} · ${reason}` : name}
          </option>
        );
      })}
    </optgroup>
  ));
}

/** Providers in the order the catalog first lists them, each with its models. */
function byProvider<T extends ListedModel>(models: readonly T[]): [string, T[]][] {
  const groups = new Map<string, T[]>();

  for (const model of models) groups.set(model.provider, [...(groups.get(model.provider) ?? []), model]);

  return [...groups];
}

/** The label, the catalog key's suffix when it differs from the wire name, and the provider when another shares the label. */
export function modelName(model: ListedModel, models: readonly ListedModel[]): string {
  const suffix = model.key !== model.model ? ` (${model.key.slice(model.provider.length + 1)})` : '';
  const shared = models.some((other) => other.label === model.label && other.provider !== model.provider);

  return `${model.label}${suffix}${shared ? ` · ${model.provider}` : ''}`;
}
