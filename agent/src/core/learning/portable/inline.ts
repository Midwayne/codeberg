import { writeLearningTrace } from '../../module-log.js';
import type { SourceObservation } from '../memory-source.js';
import { portableActive, type LearningSettings } from '../preferences.js';
import { redactSecrets } from '../redact.js';
import type { AttemptRecord, KnowledgeArtifact } from '../types.js';
import { validatePortableContent } from './response.js';
import { sourceInfo } from './sources.js';
import type { PortableStore } from './store.js';

/**
 * Appended to the extraction system prompt while sharing is on, so the same
 * call that saves a finding also writes its portable form.
 */
export const PORTABLE_EXTRACTION_ADDENDUM = `
When action is upsert, ALSO include "portable": the same finding rewritten for a general-purpose agent that cannot read the code but may query the same databases and call the same APIs. Keep tables, columns and what their values mean, query templates, API endpoints, parameters and fields, business rules, concepts and steps. Leave out file paths, line numbers, function and class names. Every identifier must appear verbatim in the input. Replace concrete ids and secrets with placeholders such as <customer_id>.
"portable":{"kind":"concept|data|api|procedure|rule","title":"...","summary":"one or two sentences","facts":["..."],"fields":[{"name":"exact identifier","meaning":"..."}],"steps":["..."],"examples":[{"description":"...","text":"query or request"}],"caveats":["..."]}`;

export function extractionAddendum(settings: LearningSettings): string {
  return portableActive(settings) ? PORTABLE_EXTRACTION_ADDENDUM : '';
}

interface InlineSource {
  portable: unknown;
  final: AttemptRecord;
  observations: SourceObservation[];
}

/**
 * Save the portable form the extractor returned. An unusable one is skipped,
 * never failing the extraction; the backfill rewrites it later.
 */
export async function saveInlinePortable(
  files: PortableStore,
  artifact: KnowledgeArtifact,
  { portable, final, observations }: InlineSource,
): Promise<boolean> {
  if (portable === undefined) return false;

  const sourceText = redactSecrets(
    [
      artifact.title,
      final.user_query,
      final.answer,
      ...observations.map((item) => item.excerpt ?? ''),
      ...(artifact.claims ?? []).flatMap((claim) => [
        claim.statement,
        ...claim.evidence.map((item) => item.quote),
      ]),
    ].join('\n'),
  );

  try {
    const content = validatePortableContent(portable, sourceText);

    await files.put({
      schema_version: 1,
      ...content,
      source: sourceInfo(artifact),
      written_at: artifact.updated_at,
    });

    return true;
  } catch (error) {
    writeLearningTrace('portable_inline_skipped', {
      artifact_id: artifact.id,
      error: String(error),
    });

    return false;
  }
}
