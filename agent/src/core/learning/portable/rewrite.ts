import { writeLearningTrace } from '../../module-log.js';
import type { Generator } from '../../types.js';
import type { LearningStore } from '../store.js';
import type { KnowledgeArtifact } from '../types.js';
import {
  PORTABLE_SYSTEM,
  portablePrompt,
  portableSourceText,
  type PortableInput,
} from './prompt.js';
import { parsePortableContent } from './response.js';
import { sourceInfo } from './sources.js';
import type { PortableEntry } from './types.js';

/** One learning-model call that turns a finding into memory usable without the code. */
export async function rewriteFinding(
  store: LearningStore,
  generator: Generator,
  artifact: KnowledgeArtifact,
  traceId?: string,
): Promise<PortableEntry> {
  const input: PortableInput = { artifact, confirmed: await confirmedExchange(store, artifact) };

  const raw = await generator.generate({
    system: PORTABLE_SYSTEM,
    prompt: portablePrompt(input),
    traceId,
  });
  const content = parsePortableContent(raw, portableSourceText(input));

  writeLearningTrace('portable_entry_written', {
    job_id: traceId,
    artifact_id: artifact.id,
    facts: content.facts.length,
    fields: content.fields.length,
    examples: content.examples.length,
  });

  return {
    schema_version: 1,
    ...content,
    source: sourceInfo(artifact),
    written_at: new Date().toISOString(),
  };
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
