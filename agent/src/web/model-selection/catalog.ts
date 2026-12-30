import { dirname } from 'node:path';

import {
  MODEL_INPUTS,
  type CatalogModel,
  type ModelInput,
  type ModelSelection,
} from '../../core/model-types.js';
import { assertMaxEffort } from '../../core/reasoning.js';
import { REASONING_EFFORTS, type ReasoningEffort } from '../../core/types.js';
import { profileFor } from '../../providers/profiles.js';
import { catalogOverrides } from './catalog-overrides.js';
import { parsePricing } from '../usage/pricing.js';
import { record as object } from '../../core/record.js';
import { readModelsFile, type ModelsFile } from '../../core/models-file.js';

export class NoAvailableProviders extends Error {
  constructor() {
    super('models.yml contains no providers available with the current credentials');
  }
}

export interface ModelCatalogOptions {
  catalogPath: string;
  defaultChat: ModelSelection;
  defaultLearning: ModelSelection;
  availableProvider?: (provider: string) => boolean;
}

function validEffort(value: unknown): value is ReasoningEffort {
  return typeof value === 'string' && REASONING_EFFORTS.includes(value as ReasoningEffort);
}

function fallbackCatalog(options: ModelCatalogOptions): CatalogModel[] {
  const defaults = new Set([options.defaultChat.key, options.defaultLearning.key]);
  const fallback = [...defaults].map((spec) => {
    const profile = profileFor(spec);
    if (
      (options.defaultChat.key === spec && options.defaultChat.effort === 'max') ||
      (options.defaultLearning.key === spec && options.defaultLearning.effort === 'max')
    ) {
      assertMaxEffort(profile.provider);
    }

    return {
      key: spec,
      model: spec,
      provider: profile.provider,
      label: profile.modelId,
      contextWindow: profile.contextWindow,
      efforts: [
        ...new Set<ReasoningEffort>([
          'provider-default',
          ...(options.defaultChat.key === spec ? [options.defaultChat.effort] : []),
          ...(options.defaultLearning.key === spec ? [options.defaultLearning.effort] : []),
        ]),
      ],
      inputs: ['text' as const],
    };
  });

  return availableModels(fallback, options.availableProvider);
}

/** Read and validate the catalog independently of a user's saved selections. */
export async function loadModelCatalog(options: ModelCatalogOptions, file?: ModelsFile): Promise<CatalogModel[]> {
  const parsed = file ?? await readModelsFile(options.catalogPath);
  if (parsed.missing) return fallbackCatalog(options);

  const providers = object(object(parsed.root)?.providers);
  if (!providers) throw new Error('models.yml must contain providers with models');

  const models: CatalogModel[] = [];
  for (const [provider, definition] of Object.entries(providers)) {
    if (!/^[a-z][a-z0-9_-]*$/.test(provider))
      throw new Error(`invalid provider in models.yml: ${provider}`);

    const entries = object(object(definition)?.models);
    if (!entries && object(definition)?.models === undefined && object(object(definition)?.decision_models)) continue;

    if (!entries) throw new Error(`models.yml provider ${provider} must define models`);

    for (const [id, definition] of Object.entries(entries)) {
      models.push(parseCatalogModel(provider, id, definition, dirname(options.catalogPath)));
    }
  }

  if (!models.length) throw new Error('models.yml must define at least one model');

  return availableModels(models, options.availableProvider);
}

function availableModels(models: CatalogModel[], accepts: ModelCatalogOptions['availableProvider']): CatalogModel[] {
  const available = accepts ? models.filter((model) => accepts(model.provider)) : models;

  if (!available.length) throw new NoAvailableProviders();

  return available;
}

function parseCatalogModel(provider: string, id: string, definition: unknown, dir: string): CatalogModel {
  const value = object(definition);
  if (!id.trim() || /\s/.test(id) || !value)
    throw new Error(`invalid model in models.yml: ${provider}:${id}`);

  const modelId = value.model ?? id;
  if (typeof modelId !== 'string' || !modelId.trim() || /\s/.test(modelId)) {
    throw new Error(`invalid model name for ${provider}:${id}`);
  }

  const window = value.context_window;
  if (!Number.isSafeInteger(window) || Number(window) < 1024) {
    throw new Error(`invalid context_window for ${provider}:${id}`);
  }

  const efforts = value.efforts;
  if (!Array.isArray(efforts) || efforts.length === 0 || !efforts.every(validEffort)) {
    throw new Error(`invalid efforts for ${provider}:${id}`);
  }

  if (efforts.includes('max')) assertMaxEffort(provider);

  const inputs = value.inputs ?? ['text'];
  if (
    !Array.isArray(inputs) ||
    inputs.length === 0 ||
    !inputs.includes('text') ||
    !inputs.every((input) => MODEL_INPUTS.includes(input as ModelInput))
  ) {
    throw new Error(`invalid inputs for ${provider}:${id}`);
  }

  const label = value.label;
  if (label !== undefined && (typeof label !== 'string' || !label.trim())) {
    throw new Error(`invalid label for ${provider}:${id}`);
  }

  return {
    pricing: parsePricing(value.pricing, `${provider}:${id}`),
    key: `${provider}:${id}`,
    model: `${provider}:${modelId}`,
    provider,
    label: typeof label === 'string' ? label : id,
    contextWindow: Number(window),
    efforts: [...new Set(efforts)],
    inputs: [...new Set(inputs)] as ModelInput[],
    ...catalogOverrides(value, `${provider}:${id}`, dir),
  };
}

export { object, validEffort };
