import type { UIMessage } from 'ai';
import type { CodebaseLearnings } from './codebase/learnings.js';
import { DatasetStore } from './datasets.js';
import { DreamingReports } from './dreaming/reports.js';
import type { DreamingDecision } from './dreaming/types.js';
import { EvaluationReports } from './evaluation/reports.js';
import type { LearningSettings } from './preferences.js';
import { DurableJobQueue } from './queue.js';
import {
  activeJobs,
  isUpdating,
  isWorking,
  waitForCurrent,
  withMaintenance,
} from './service/activity.js';
import { feedback, recordSession } from './service/capture.js';
import { decideDreaming, knowledgeIndex, requestDreaming } from './service/dreaming.js';
import { initialize, stop } from './service/lifecycle.js';
import { refreshEvaluations } from './service/evaluations.js';
import { refreshKnowledge } from './service/refresh.js';
import { getSettings, updateSettings } from './service/settings.js';
import { LearningServiceState, type LearningServiceOptions } from './service/state.js';
import { LearningStore } from './store.js';
import { activeProfileContext } from './service/profile.js';
import type { ProfileStore } from './profile/store.js';
import type { PortableMemory } from './portable/memory.js';
import { learningProblems } from './service/problems.js';
import type { FeedbackLabel, FeedbackRating, FeedbackRecord } from './types.js';
import { KnowledgeWorker } from './worker.js';

export class LearningService {
  private readonly state: LearningServiceState;

  constructor(options: LearningServiceOptions = {}) {
    this.state = new LearningServiceState(options);
  }

  get store(): LearningStore {
    return this.state.store;
  }

  get dreamingReports(): DreamingReports {
    return this.state.dreamingReports;
  }

  get evaluationReports(): EvaluationReports {
    return this.state.evaluations?.reports ?? new EvaluationReports(this.store.root);
  }

  refreshEvaluations(): Promise<void> {
    return refreshEvaluations(this.state);
  }

  get queue(): DurableJobQueue {
    return this.state.queue;
  }

  get worker(): KnowledgeWorker | undefined {
    return this.state.worker;
  }

  get datasets(): DatasetStore {
    return this.state.datasets;
  }

  /** Opt-in background studies of the project's code. */
  get codebase(): CodebaseLearnings {
    return this.state.codebase;
  }

  /**
   * Changes when settings, knowledge, remembered notes or a consolidation
   * decision (also one made by another process sharing this data) change, so chats rebuild their prompt.
   */
  get settingsRevision() {
    return (
      this.state.settingsRevision +
      this.state.profile.revision +
      this.state.dreamingReports.revision() +
      this.state.codebase.revision
    );
  }

  get settings(): LearningSettings {
    return this.state.settings;
  }

  get knowledgeEnabled(): boolean {
    return this.state.knowledgeEnabled;
  }

  get datasetEnabled(): boolean {
    return this.state.datasetEnabled;
  }

  getSettings(): Promise<LearningSettings> {
    return getSettings(this.state);
  }

  updateSettings(patch: unknown): Promise<LearningSettings> {
    return updateSettings(this.state, patch);
  }

  initialize(): Promise<void> {
    return initialize(this.state);
  }

  /** Manual requests work independently of extraction and daily scheduling. */
  requestDreaming() {
    return requestDreaming(this.state);
  }

  decideDreaming(id: string, action: DreamingDecision) {
    return decideDreaming(this.state, id, action);
  }

  knowledgeIndex(): Promise<string> {
    return knowledgeIndex(this.state);
  }

  /** Problems a user should see in Saved memory, such as a failing background step. */
  problems(): string[] {
    return learningProblems(this.state);
  }

  /** Whether a learning model is configured; findings are ported only with one. */
  get hasLearningModel(): boolean {
    return this.state.hasGenerator;
  }

  /** The memory pack for agents that cannot read the codebase. */
  get portable(): PortableMemory {
    return this.state.portable;
  }

  /** Learned working-style notes; kept while paused so they can still be reviewed. */
  get profile(): ProfileStore {
    return this.state.profile;
  }

  profileContext(): Promise<string> {
    return activeProfileContext(this.state);
  }

  recordSession(
    conversationId: string,
    messages: UIMessage[],
    parentConversationId?: string,
  ): Promise<void> {
    return recordSession(this.state, conversationId, messages, parentConversationId);
  }

  feedback(input: {
    conversationId: string;
    messageId: string;
    rating: FeedbackRating;
    label: FeedbackLabel;
    reason?: string;
  }): Promise<{ feedback: FeedbackRecord; jobId?: string; jobStatus?: string }> {
    return feedback(this.state, input);
  }

  get busy(): boolean {
    return Boolean(
      this.state.background || this.state.checking || this.state.maintenance || this.isWorking(),
    );
  }

  isWorking(): boolean {
    return isWorking(this.state);
  }

  /** Cheap, current execution state for the UI activity indicator. */
  isUpdating(): boolean {
    return isUpdating(this.state);
  }

  activeJobs(): Promise<number> {
    return activeJobs(this.state);
  }

  waitForCurrent(): Promise<void> {
    return waitForCurrent(this.state);
  }

  /** Quiesce derived-data writers while resource cleanup runs. */
  withMaintenance<T>(action: () => Promise<T>): Promise<T> {
    return withMaintenance(this.state, action);
  }

  stop(): void {
    return stop(this.state);
  }

  /** Recheck memory against live repos; durable knowledge jobs perform the refresh. */
  refreshKnowledge(sources?: Iterable<string>): Promise<void> {
    return refreshKnowledge(this.state, sources);
  }
}
