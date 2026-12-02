import { writeLearningTrace, writeModuleLog } from '../../module-log.js';
import { sourceRevision } from '../datasets.js';
import { DreamingConsolidator } from '../dreaming/consolidator.js';
import { DreamingReports } from '../dreaming/reports.js';
import { memorySourceState } from '../memory-source.js';
import { classifyFailure } from '../queue.js';
import type { KnowledgeJob } from '../types.js';
import { KNOWLEDGE_EXTRACTION_VERSION, LearningPaused } from './constants.js';
import { process } from './extraction.js';
import { extractProfile } from '../profile/extract.js';
import { learnProcedure } from '../procedure/learn.js';
import { enabledType, jobEnabled, packActive } from './policy.js';
import type { KnowledgeWorkerState } from './state.js';

export async function drain(state: KnowledgeWorkerState): Promise<void> {
  for (;;) {
    if (state.stopping || state.paused) return;

    const type = enabledType(state);
    if (type === false) return;

    const job = await state.queue.claim(type, (job) => jobEnabled(state, job));
    if (!job) return;

    if (!jobEnabled(state, job)) {
      await state.queue.release(job);
      return;
    }

    state.processing = true;
    writeModuleLog('learning-agent', 'job_started', { id: job.job_id, type: job.type });
    try {
      const more = await runJob(state, job);
      await state.queue.complete(job);
      await followPortable(state, job, more);
      writeModuleLog('learning-agent', 'job_completed', { id: job.job_id, type: job.type });
    } catch (error) {
      if (error instanceof LearningPaused) {
        await state.queue.release(job);
        continue;
      }

      const category = classifyFailure(error);
      await state.queue.fail(job, category, String(error));
      writeLearningTrace('job_failed', { job_id: job.job_id, category, error: String(error) });
      writeModuleLog('learning-agent', 'job_failed', {
        id: job.job_id,
        type: job.type,
        category,
        error: String(error),
      });
    } finally {
      state.processing = false;
    }
  }
}

/** Jobs that can change knowledge or notes keep the portable pack in step. */
const PORTABLE_TRIGGERS: KnowledgeJob['type'][] = [
  'extract_knowledge',
  'consolidate_knowledge',
  'extract_profile',
];

/** Never throws: the job is already complete, and the 30-minute catch-up repeats the sync. */
async function followPortable(
  state: KnowledgeWorkerState,
  job: KnowledgeJob,
  backlog: boolean,
): Promise<void> {
  if (!packActive(state)) return;

  try {
    if (PORTABLE_TRIGGERS.includes(job.type)) await state.queue.enqueuePortableSync();

    // A fresh job per batch, queued after completion, starts with a clean retry count.
    if (job.type === 'rewrite_portable' && backlog) await state.queue.enqueuePortableBackfill();
  } catch (error) {
    writeModuleLog('learning-agent', 'portable_sync_enqueue_failed', {
      id: job.job_id,
      error: String(error),
    });
  }
}

/** Returns true when a backfill leaves findings waiting for another batch. */
async function runJob(state: KnowledgeWorkerState, job: KnowledgeJob): Promise<boolean> {
  if (job.type === 'rewrite_portable') return state.portable.backfill(state.generator!, job);

  if (job.type === 'sync_portable') {
    await state.portable.sync(state.queue);
  } else if (job.type === 'evaluate_output') {
    await state.evaluations!.process(job.interaction_id, job.attempt_count);
  } else if (job.type === 'extract_profile') {
    // A changed profile bumps its own revision, which rebuilds chat prompts.
    await extractProfile(
      state.store,
      state.profile,
      state.generator!,
      job.interaction_id,
      job.job_id,
    );
  } else if (job.type === 'consolidate_knowledge') {
    await new DreamingConsolidator(
      state.store,
      new DreamingReports(state.store.root),
      state.generator!,
      () => state.settings().categories,
    ).plan(job.interaction_id);
  } else {
    const interaction = await state.store.interaction(job.interaction_id);
    job.source_revision = sourceRevision(interaction.attempts, interaction.feedback);
    if (job.type === 'extract_dataset')
      await state.datasets.extract(job.interaction_id, state.settings().kinds);
    else {
      job.extraction_version = KNOWLEDGE_EXTRACTION_VERSION;
      const artifacts = (await state.store.knowledgeArtifacts()).filter((artifact) =>
        artifact.source_interactions.includes(job.interaction_id),
      );
      if (artifacts[0])
        job.source_code_revision = (
          await memorySourceState(artifacts[0], await state.store.repositories())
        ).revision;

      await process(state, job);
      await learnProcedure(state, job);
    }
  }

  return false;
}
