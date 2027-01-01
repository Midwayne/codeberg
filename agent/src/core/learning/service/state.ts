import { writeModuleLog } from '../../module-log.js';
import type { Generator } from '../../types.js';
import { DatasetStore } from '../datasets.js';
import { DreamingReports } from '../dreaming/reports.js';
import { AutomaticEvaluations } from '../evaluation/automatic.js';
import type { EvaluationRuntime } from '../evaluation/automatic-types.js';
import { codebaseLearningsActive, DEFAULT_LEARNING_SETTINGS, profileActive, type LearningSettings } from '../preferences.js';
import { CodebaseLearnings } from '../codebase/learnings.js';
import type { CodebaseStudyRuntime } from '../codebase/types.js';
import { DurableJobQueue } from '../queue.js';
import { LearningSettingsStore } from '../settings.js';
import { ProfileStore } from '../profile/store.js';
import { PortableMemory } from '../portable/memory.js';
import type { KnowledgeSourceWatcher } from '../source-watcher.js';
import { LearningStore, defaultLearningRoot } from '../store.js';
import type { RepositoryVersion } from '../types.js';
import { KnowledgeWorker } from '../worker.js';
import { createSourceWatcher } from './refresh.js';
import { refreshEvaluations } from './evaluations.js';
import { syncWatcher } from './background.js';
import { notesChanged } from './portable.js';

export interface LearningServiceOptions {
  root?: string;
  generator?: Generator;
  evaluation?: EvaluationRuntime;
  /** Runs opt-in codebase studies; only the web app provides one. */
  codebaseStudy?: CodebaseStudyRuntime;
  repositories?: () => Promise<RepositoryVersion[]>;
  /** Freshness checks need commit IDs and paths, but never branch names. */
  sourceVersions?: () => Promise<RepositoryVersion[]>;
  /** Current project paths when watch membership is available without reading Git. */
  watchRoots?: () => string[];
  /**
   * Whether this service maintains the memory pack. Only the web app's does;
   * an agent created elsewhere through the library never publishes or withdraws it.
   */
  packWriter?: boolean;
}

export class LearningServiceState {
  readonly store: LearningStore;

  readonly dreamingReports: DreamingReports;

  readonly profile: ProfileStore;

  readonly queue: DurableJobQueue;

  readonly portable: PortableMemory;

  readonly stopNotes: () => void;

  readonly worker?: KnowledgeWorker;

  readonly datasets: DatasetStore;

  readonly evaluations?: AutomaticEvaluations;

  readonly hasGenerator: boolean;

  readonly packWriter: boolean;

  readonly settingsStore: LearningSettingsStore;

  readonly codebase: CodebaseLearnings;

  preferences = structuredClone(DEFAULT_LEARNING_SETTINGS);

  settingsRevision = 0;

  get settings(): LearningSettings {
    return structuredClone(this.preferences);
  }

  get knowledgeCaptureEnabled(): boolean {
    return (
      this.preferences.enabled &&
      this.preferences.knowledge &&
      this.preferences.knowledgeCapture &&
      Object.values(this.preferences.categories).some(Boolean)
    );
  }

  get knowledgeEnabled(): boolean {
    return (
      this.preferences.enabled &&
      this.preferences.knowledge &&
      this.hasGenerator &&
      Object.values(this.preferences.categories).some(Boolean)
    );
  }

  /** Profile extraction needs saved history and a learning model. */
  get profileCaptureEnabled(): boolean {
    return profileActive(this.preferences) && this.hasGenerator;
  }

  get datasetEnabled(): boolean {
    return (
      this.preferences.enabled &&
      this.preferences.datasets &&
      Object.values(this.preferences.kinds).some(Boolean)
    );
  }

  starting?: Promise<void>;

  initialized = false;

  refreshTimer?: NodeJS.Timeout;

  checking?: Promise<void>;

  background?: Promise<void>;

  stopping = false;

  maintenance = false;

  pendingSources = new Set<string>();

  /** The consolidation decision revision the memory pack last followed. */
  seenDecisionRevision = 0;

  /** Background steps that failed on their last run, by step name. */
  readonly problems = new Map<string, string>();

  /** Serializes manual consolidation requests so double clicks queue one run. */
  dreamingRequest: Promise<unknown> = Promise.resolve();

  fullScanRequested = false;

  readonly sourceVersions: () => Promise<RepositoryVersion[]>;

  readonly sourceWatcher: KnowledgeSourceWatcher;

  constructor(options: LearningServiceOptions = {}) {
    const root = options.root ?? defaultLearningRoot();
    this.store = new LearningStore(root, options.repositories);
    this.dreamingReports = new DreamingReports(root);
    this.profile = new ProfileStore(root);
    this.queue = new DurableJobQueue(root);
    this.portable = new PortableMemory(this.store, this.profile, () => this.preferences);
    this.stopNotes = this.profile.onChange(() => notesChanged(this));
    this.hasGenerator = Boolean(options.generator);
    this.packWriter = options.packWriter === true;
    this.settingsStore = new LearningSettingsStore(root);
    this.codebase = codebaseLearnings(this, root, options);
    this.datasets = new DatasetStore(this.store, () => refreshEvaluations(this));
    if (options.evaluation)
      this.evaluations = new AutomaticEvaluations(
        this.store,
        this.datasets,
        this.queue,
        options.evaluation,
        () =>
          this.preferences.enabled &&
          this.preferences.datasets &&
          this.preferences.evals &&
          !this.stopping &&
          !this.maintenance,
      );

    this.sourceVersions = options.sourceVersions ?? (() => this.store.repositories());
    this.sourceWatcher = createSourceWatcher(this, options.watchRoots);

    this.worker = new KnowledgeWorker(
      this.store,
      this.queue,
      options.generator,
      () => {
        this.settingsRevision++;
        void syncWatcher(this).catch((error: unknown) => {
          console.error('knowledge source watcher update failed:', error);
          writeModuleLog('learning-agent', 'watcher_update_failed', { error: String(error) });
        });
      },
      () => this.preferences,
      this.datasets,
      this.evaluations,
      this.profile,
      this.packWriter,
    );
  }
}

/**
 * Notes reach chats while opted in. Studies also wait out stopping and
 * maintenance, which must not hide notes from a chat built meanwhile.
 */
function codebaseLearnings(state: LearningServiceState, root: string, options: LearningServiceOptions): CodebaseLearnings {
  return new CodebaseLearnings({ root, runtime: options.codebaseStudy, repositories: options.repositories,
    active: () => codebaseLearningsActive(state.preferences),
    canStudy: () => !state.stopping && !state.maintenance });
}
