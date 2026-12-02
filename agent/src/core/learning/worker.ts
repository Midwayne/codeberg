import type { Generator } from '../types.js';
import { DatasetStore } from './datasets.js';
import type { AutomaticEvaluations } from './evaluation/automatic.js';
import { DEFAULT_LEARNING_SETTINGS, type LearningSettings } from './preferences.js';
import { DurableJobQueue } from './queue.js';
import { LearningStore } from './store.js';
import type { ProfileStore } from './profile/store.js';
import {
  initialize,
  isProcessing,
  isRunning,
  pause,
  resume,
  runUntilIdle,
  stop,
  waitForCurrent,
  wake,
} from './worker/lifecycle.js';
import { KnowledgeWorkerState } from './worker/state.js';

export class KnowledgeWorker {
  private readonly state: KnowledgeWorkerState;

  constructor(
    store: LearningStore,
    queue: DurableJobQueue,
    generator?: Generator,
    onKnowledgeChanged?: () => void,
    settings: () => LearningSettings = () => DEFAULT_LEARNING_SETTINGS,
    datasets = new DatasetStore(store),
    evaluations?: AutomaticEvaluations,
    profile?: ProfileStore,
    /** Only the web app maintains the memory pack; other processes leave its jobs alone. */
    packWriter = true,
  ) {
    this.state = new KnowledgeWorkerState(
      store,
      queue,
      generator,
      onKnowledgeChanged,
      settings,
      datasets,
      evaluations,
      profile,
      packWriter,
    );
  }

  initialize(): Promise<void> {
    return initialize(this.state);
  }

  wake(): void {
    return wake(this.state);
  }

  /** Stop taking work; a processing lease is recovered after restart if interrupted. */
  stop(): void {
    return stop(this.state);
  }

  isRunning(): boolean {
    return isRunning(this.state);
  }

  /** A claimed job is executing, rather than waiting, polling, or retrying later. */
  isProcessing(): boolean {
    return isProcessing(this.state);
  }

  pause(): void {
    return pause(this.state);
  }

  resume(): void {
    return resume(this.state);
  }

  waitForCurrent(): Promise<void> {
    return waitForCurrent(this.state);
  }

  runUntilIdle(): Promise<void> {
    return runUntilIdle(this.state);
  }
}

export { KNOWLEDGE_EXTRACTION_VERSION } from './worker/constants.js';
