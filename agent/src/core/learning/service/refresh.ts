import { writeModuleLog } from '../../module-log.js';
import { memorySourceState, sourceKey, type SourceObservation } from '../memory-source.js';
import { KnowledgeSourceWatcher } from '../source-watcher.js';
import { stableId } from '../store.js';
import { syncWatcher, wakeWorker } from './background.js';
import type { LearningServiceState } from './state.js';

export function createSourceWatcher(
  state: LearningServiceState,
  watchRoots?: () => string[],
): KnowledgeSourceWatcher {
  const onChange = (sources: Set<string>) => {
    void refreshKnowledge(state, sources).catch((error: unknown) => {
      console.error('knowledge source refresh failed:', error);
      writeModuleLog('learning-agent', 'source_refresh_failed', { error: String(error) });
    });
  };

  return new KnowledgeSourceWatcher(state.store, onChange, watchRoots);
}

export function refreshKnowledge(
  state: LearningServiceState,
  sources?: Iterable<string>,
): Promise<void> {
  if (
    !state.knowledgeEnabled ||
    !state.preferences.knowledgeRefresh ||
    state.stopping ||
    state.maintenance
  )
    return Promise.resolve();

  if (sources) for (const source of sources) state.pendingSources.add(source);
  else state.fullScanRequested = true;

  state.checking ??= drainScans(state).finally(() => {
    state.checking = undefined;
  });

  return state.checking;
}

async function drainScans(state: LearningServiceState): Promise<void> {
  while (state.fullScanRequested || state.pendingSources.size) {
    const sources = state.fullScanRequested ? undefined : new Set(state.pendingSources);
    state.fullScanRequested = false;
    state.pendingSources.clear();
    await scanKnowledge(state, sources);
  }
}

async function scanKnowledge(
  state: LearningServiceState,
  sources?: Set<string>,
): Promise<void> {
  const artifacts = await state.store.knowledgeArtifacts();
  const repositories = artifacts.length ? await state.store.repositories() : [];

  const sourceCache = new Map<string, Promise<SourceObservation>>();
  for (const artifact of artifacts) {
    if (state.stopping || !state.knowledgeEnabled || !state.preferences.knowledgeRefresh) return;

    if (!state.preferences.categories[artifact.category]) continue;

    if (sources && !artifact.source_refs?.some((ref) => sources.has(sourceKey(ref)))) continue;

    const sourceState = await memorySourceState(artifact, repositories, sourceCache);
    if (sourceState.fresh && artifact.status !== 'needs_verification') continue;

    for (const id of artifact.source_interactions) {
      const job = await state.queue.get(stableId('job', 'extract_knowledge', id));
      if (
        job?.source_code_revision === sourceState.revision &&
        ['completed', 'failed'].includes(job.status)
      )
        continue;

      await state.queue.enqueueKnowledge(id, { requeueCompleted: true, sourceRefresh: true });
    }
  }

  wakeWorker(state);
  await syncWatcher(state);
}
