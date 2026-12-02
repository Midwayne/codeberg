import { moduleLogDirectory } from '../../module-log.js';
import type { Generator } from '../../types.js';
import { DatasetStore } from '../datasets.js';
import type { AutomaticEvaluations } from '../evaluation/automatic.js';
import { DEFAULT_LEARNING_SETTINGS, type LearningSettings } from '../preferences.js';
import { DurableJobQueue } from '../queue.js';
import { LearningStore } from '../store.js';
import { ProfileStore } from '../profile/store.js';
import { PortableMemory } from '../portable/memory.js';

export class KnowledgeWorkerState {
  readonly logDir = moduleLogDirectory();

  running?: Promise<void>;

  retryTimer?: NodeJS.Timeout;

  stopping = false;

  paused = false;

  processing = false;

  readonly profile: ProfileStore;

  readonly portable: PortableMemory;

  constructor(
    readonly store: LearningStore,
    readonly queue: DurableJobQueue,
    readonly generator?: Generator,
    readonly onKnowledgeChanged?: () => void,
    readonly settings: () => LearningSettings = () => DEFAULT_LEARNING_SETTINGS,
    readonly datasets = new DatasetStore(store),
    readonly evaluations?: AutomaticEvaluations,
    profile?: ProfileStore,
    readonly packWriter = true,
  ) {
    this.profile = profile ?? new ProfileStore(store.root);
    this.portable = new PortableMemory(store, this.profile, settings);
  }
}
