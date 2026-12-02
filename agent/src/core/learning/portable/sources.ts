import { createHash } from 'node:crypto';

import { withoutUserNotes } from '../artifact-body.js';
import { KNOWLEDGE_CATEGORIES, type LearningSettings } from '../preferences.js';
import type { LearningStore } from '../store.js';
import type { KnowledgeArtifact, KnowledgeConfidence } from '../types.js';
import type { PortableSourceInfo } from './types.js';

const CONFIDENCE_ORDER: KnowledgeConfidence[] = ['high', 'medium', 'low'];

/** Findings that may enter the pack: current against the code, in enabled categories, newest per topic. */
export async function portableSources(
  store: LearningStore,
  settings: LearningSettings,
): Promise<KnowledgeArtifact[]> {
  if (!settings.knowledge) return [];

  const current = await store.currentKnowledgeArtifacts();

  return selectSources(current, settings);
}

export function selectSources(
  artifacts: KnowledgeArtifact[],
  settings: LearningSettings,
): KnowledgeArtifact[] {
  const included = artifacts.filter(
    (artifact) =>
      artifact.status === 'active' &&
      !artifact.merged_into &&
      settings.categories[artifact.category],
  );

  return newestPerTopic(included).sort(compareArtifacts);
}

export function sourceInfo(artifact: KnowledgeArtifact): PortableSourceInfo {
  const quoted = artifact.verification !== 'user' && Boolean(artifact.claims?.length);

  return {
    artifact_id: artifact.id,
    category: artifact.category,
    confidence: artifact.confidence,
    provenance: quoted ? 'source_verified' : 'user_confirmed',
    fingerprint: fingerprint(artifact),
    updated_at: artifact.updated_at,
  };
}

/** Hash of everything the rewrite reads, so unrelated metadata changes cost no model call. */
export function fingerprint(artifact: KnowledgeArtifact): string {
  const content = [
    artifact.category,
    artifact.title,
    // Chats and the pack see the body without provisional notes; so does the fingerprint.
    withoutUserNotes(artifact.body),
    JSON.stringify(artifact.claims ?? []),
  ];

  return createHash('sha256').update(content.join('\0')).digest('hex').slice(0, 32);
}

/** Two records on the same topic keep only the newer, matching how chats replace findings. */
function newestPerTopic(artifacts: KnowledgeArtifact[]): KnowledgeArtifact[] {
  const byTopic = new Map<string, KnowledgeArtifact>();

  for (const artifact of artifacts) {
    const key = `${artifact.category}\0${artifact.slug || artifact.title.trim().toLowerCase()}`;
    const current = byTopic.get(key);

    if (!current || artifact.updated_at > current.updated_at) byTopic.set(key, artifact);
  }

  return [...byTopic.values()];
}

/** Most useful first: higher confidence, then category, then newest. */
export function byConfidence(a: KnowledgeArtifact, b: KnowledgeArtifact): number {
  const confidence =
    CONFIDENCE_ORDER.indexOf(a.confidence) - CONFIDENCE_ORDER.indexOf(b.confidence);

  return confidence || compareArtifacts(a, b);
}

function compareArtifacts(a: KnowledgeArtifact, b: KnowledgeArtifact): number {
  const category =
    KNOWLEDGE_CATEGORIES.indexOf(a.category) - KNOWLEDGE_CATEGORIES.indexOf(b.category);
  if (category) return category;

  const confidence =
    CONFIDENCE_ORDER.indexOf(a.confidence) - CONFIDENCE_ORDER.indexOf(b.confidence);
  if (confidence) return confidence;

  return b.updated_at.localeCompare(a.updated_at);
}
