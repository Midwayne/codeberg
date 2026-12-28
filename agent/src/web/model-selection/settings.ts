import { join } from 'node:path';

import type { ModelWriter } from './writer.js';
import { readChoices, writeChoices } from './persistence.js';
import type { CatalogModel, JudgeSettings, ModelSelection, ModelSettings, SubagentSettings } from '../../core/model-types.js';
import { codebergHome } from '../../core/paths.js';
import { loadModelCatalog, object, validEffort, type ModelCatalogOptions } from './catalog.js';
import { loadDecisionCatalog, resolveDecision } from '../../core/decisions/catalog.js';

import { HttpError } from '../../core/http-error.js';
import { readModelsFile, type ModelsFile } from '../../core/models-file.js';
import { resolveOptional, resolveSwitched } from './optional.js';

export type {
  CatalogModel,
  ModelInput,
  ModelSelection,
  ModelSelections,
  ModelSettings,
} from '../../core/model-types.js';

type SwitchedRole = SubagentSettings & JudgeSettings;

export class ModelSelectionError extends HttpError {
  constructor(message: string) {
    super(400, message);
  }
}

export class ModelSettingsStore {
  private readonly catalog: ModelCatalogOptions;
  private readonly settingsPath: string;
  private readonly writer?: ModelWriter;
  private writing: Promise<void> = Promise.resolve();
  private readonly env: NodeJS.ProcessEnv;

  constructor(options: {
    home?: string;
    env?: NodeJS.ProcessEnv;
    catalogPath?: string;
    writer?: ModelWriter;
    defaultChat: ModelSelection;
    defaultLearning: ModelSelection;
    availableProvider?: (provider: string) => boolean;
  }) {
    const home = options.home ?? codebergHome(options.env);
    this.writer = options.writer;
    this.env = options.env ?? process.env;
    this.catalog = {
      catalogPath: options.catalogPath ?? join(home, 'models.yml'),
      defaultChat: options.defaultChat,
      defaultLearning: options.defaultLearning,
      availableProvider: options.availableProvider,
    };
    this.settingsPath = join(home, 'model-settings.json');
  }

  async current(): Promise<ModelSettings> {
    return (await this.snapshot()).settings;
  }

  private async snapshot() {
    // Both catalogs come from one models.yml parse, read alongside the saved choices.
    const [file, stored] = await Promise.all([readModelsFile(this.catalog.catalogPath), readChoices(this.settingsPath)]);
    const settings = await this.resolveSettings(file, stored.values);

    return { settings, stored };
  }

  async defaults(file: ModelsFile): Promise<ModelSettings> {
    return this.resolveSettings(file);
  }

  get catalogPath(): string {
    return this.catalog.catalogPath;
  }

  private async resolveSettings(file: ModelsFile, values?: Record<string, unknown>): Promise<ModelSettings> {
    const models = await loadModelCatalog(this.catalog, file);
    const catalog = await loadDecisionCatalog(this.catalog.catalogPath, this.env, file);

    return {
      models,
      decisionModels: catalog.decisionModels,
      decisions: resolveDecision(catalog, values?.decisions),
      chat: this.resolve(values?.chat, this.catalog.defaultChat, models),
      learning: this.resolve(values?.learning, this.catalog.defaultLearning, models),
      summary: resolveOptional(values?.summary, models),
      judge: resolveSwitched(values?.judge, models, true),
      subagents: resolveSwitched(values?.subagents, models, true),
    };
  }

  /** Providers the catalog names, whether or not their credentials are set. */
  async catalogProviders(): Promise<string[]> {
    const models = await loadModelCatalog({ ...this.catalog, availableProvider: undefined });

    return [...new Set(models.map((model) => model.provider))].filter(Boolean);
  }

  async update(input: unknown): Promise<ModelSettings> {
    const values = object(input);
    if (!values) throw new ModelSelectionError('settings must have chat and learning selections');

    // Serialize validation and writes so two browser tabs cannot overwrite each other.
    const update = this.writing.then(async () => {
      const { settings: current, stored } = await this.snapshot();
      const { models } = current;

      const chat = this.validate(values.chat, models);
      const learning = this.validate(values.learning, models);
      const summary = values.summary == null ? values.summary : this.validate(values.summary, models);

      const judge = values.judge === undefined
        ? undefined
        : this.validateSwitched(values.judge, models, 'judge');
      const subagents = values.subagents === undefined
        ? undefined
        : this.validateSwitched(values.subagents, models, 'subagents');

      const decisions = values.decisions;
      if (
        decisions != null &&
        (typeof decisions !== 'string' || !current.decisionModels?.some((model) => model.key === decisions))
      ) {
        throw new ModelSelectionError('unknown or unavailable decision model');
      }

      const changes = { chat, learning, summary, judge, subagents, decisions };
      await writeChoices(this.settingsPath, stored, changes, this.writer);
    });

    this.writing = update.catch(() => undefined);
    await update;

    return this.current();
  }

  private resolve(raw: unknown, fallback: ModelSelection, models: CatalogModel[]): ModelSelection {
    for (const candidate of [raw, fallback]) {
      const input = object(candidate);
      const effort = input?.effort;
      if (!validEffort(effort)) continue;

      // Old settings used `model` for the wire name; new settings use a stable key.
      const item =
        typeof input?.key === 'string'
          ? models.find((entry) => entry.key === input.key && entry.efforts.includes(effort))
          : (models.find(
              (entry) => entry.model === input?.model && entry.efforts.includes(effort),
            ) ??
            models.find((entry) => entry.key === input?.model && entry.efforts.includes(effort)));

      if (item) return { key: item.key, effort };
    }

    const first = models.find(
      (model) => !this.catalog.availableProvider || this.catalog.availableProvider(model.provider),
    );
    if (!first)
      throw new Error('models.yml contains no providers available with the current credentials');

    return { key: first.key, effort: first.efforts[0] };
  }

  private validateSwitched(raw: unknown, models: CatalogModel[], role: string): SwitchedRole {
    const input = object(raw);
    if (typeof input?.enabled !== 'boolean') throw new ModelSelectionError(`${role} needs an enabled switch`);

    const model = input.model == null ? null : this.validate(input.model, models);

    return { enabled: input.enabled, model };
  }

  private validate(raw: unknown, models: CatalogModel[]): ModelSelection {
    const input = object(raw);
    const item = models.find((entry) => entry.key === input?.key);
    if (
      !item ||
      (this.catalog.availableProvider && !this.catalog.availableProvider(item.provider))
    ) {
      throw new ModelSelectionError('unknown or unavailable model');
    }

    if (!validEffort(input?.effort) || !item.efforts.includes(input.effort)) {
      throw new ModelSelectionError(`unsupported effort for ${item.key}`);
    }

    return { key: item.key, effort: input.effort };
  }
}
