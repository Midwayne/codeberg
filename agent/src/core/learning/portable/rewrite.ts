import { isRecord } from '../../record.js';
import { writeLearningTrace } from '../../module-log.js';
import type { Generator } from '../../types.js';
import { invalidResponse } from '../failure.js';
import { parseModelJson } from '../knowledge-response.js';
import type { LearningStore } from '../store.js';
import type { KnowledgeArtifact } from '../types.js';
import {
  PORTABLE_SYSTEM,
  portablePrompt,
  portableSourceText,
  type PortableInput,
} from './prompt.js';
import { validatePortableContent } from './response.js';
import { sourceInfo } from './sources.js';
import type { PortableEntry } from './types.js';

/** Findings ported per learning-model call when backfilling existing knowledge. */
export const BACKFILL_BATCH = 6;

/**
 * One call rewrites a batch of existing findings. Each entry is checked on its
 * own; findings whose entry is missing or ungrounded are returned as rejected.
 */
export async function rewriteFindings(
  store: LearningStore,
  generator: Generator,
  artifacts: KnowledgeArtifact[],
  traceId?: string,
): Promise<{ entries: PortableEntry[]; rejected: KnowledgeArtifact[] }> {
  const inputs = await Promise.all(
    artifacts.map(async (artifact) => ({
      artifact,
      confirmed: await confirmedExchange(store, artifact),
    })),
  );

  const raw = await generator.generate({
    system: PORTABLE_SYSTEM,
    prompt: portablePrompt(inputs),
    traceId,
  });
  const replies = replyById(raw);

  const entries: PortableEntry[] = [];
  const rejected: KnowledgeArtifact[] = [];

  for (const input of inputs) {
    const entry = groundedEntry(input, replies.get(input.artifact.id));

    if (entry) entries.push(entry);
    else rejected.push(input.artifact);
  }

  writeLearningTrace('portable_backfill', {
    job_id: traceId,
    written: entries.length,
    rejected: rejected.length,
  });

  return { entries, rejected };
}

function replyById(raw: string): Map<string, unknown> {
  const value = parseModelJson(raw, 'portable memory writer');
  if (!isRecord(value) || !Array.isArray(value.entries))
    throw invalidResponse('portable memory writer returned no entries list');

  return new Map(value.entries.filter(isRecord).map((entry) => [String(entry.id), entry]));
}

function groundedEntry(input: PortableInput, reply: unknown): PortableEntry | undefined {
  if (reply === undefined) return undefined;

  try {
    const content = validatePortableContent(reply, portableSourceText(input));

    return {
      schema_version: 1,
      ...content,
      source: sourceInfo(input.artifact),
      written_at: new Date().toISOString(),
    };
  } catch {
    return undefined;
  }
}

/** The newest confirmed question and answer adds field meanings and queries the claims omit. */
async function confirmedExchange(
  store: LearningStore,
  artifact: KnowledgeArtifact,
): Promise<PortableInput['confirmed']> {
  const interactionId = artifact.source_interactions.at(-1);
  if (!interactionId) return undefined;

  try {
    const { attempts } = await store.interaction(interactionId);
    const latest = attempts.filter((attempt) => attempt.answer.trim()).at(-1);

    return latest ? { question: latest.user_query, answer: latest.answer } : undefined;
  } catch {
    // History may have been cleared while the finding was kept.
    return undefined;
  }
}
