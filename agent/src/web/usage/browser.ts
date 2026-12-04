import type { BrowserUsageSink } from '../../core/browser/protocol.js';
import type { CatalogModel } from '../../core/model-types.js';
import type { Project } from '../../core/projects.js';
import { captureUsage } from './model.js';
import type { UsageStore } from './store.js';

type Catalog = { current(): Promise<{ models: readonly CatalogModel[] }> };

/** Browser Use runs outside the AI SDK, so its worker's totals are recorded per task. */
export function browserUsageTracker(store: UsageStore, settings: Catalog, project?: Project): BrowserUsageSink {
  return async (model, usage) => {
    const entry = await settings.current()
      .then(({ models }) => models.find((candidate) => candidate.model === model))
      .catch(() => undefined);

    await captureUsage(store, {
      model, key: entry?.key ?? model, kind: 'browser', project: project?.id, projectName: project?.name,
    }, {
      inputTokens: { total: usage.inputTokens, noCache: undefined,
        cacheRead: usage.cacheReadTokens, cacheWrite: usage.cacheWriteTokens },
      outputTokens: { total: usage.outputTokens, text: undefined, reasoning: undefined },
    }, entry?.pricing);
  };
}
