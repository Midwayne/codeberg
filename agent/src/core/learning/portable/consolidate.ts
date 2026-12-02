import { KNOWLEDGE_CATEGORIES, type LearningSettings } from '../preferences.js';
import type { ProfileNote } from '../profile/types.js';
import { redactSecrets } from '../redact.js';
import type { KnowledgeArtifact, KnowledgeConfidence } from '../types.js';
import type { PortableEntry, PortableMemoryPack, PortableNote } from './types.js';

const CONFIDENCE_ORDER: KnowledgeConfidence[] = ['high', 'medium', 'low'];

/**
 * Merge current knowledge and notes into one pack. Pure: callers pass only
 * artifacts that are still fresh against the code.
 */
export function consolidatePortableMemory(
  artifacts: KnowledgeArtifact[],
  notes: ProfileNote[],
  settings: LearningSettings,
  now = new Date(),
): PortableMemoryPack {
  const kept = settings.knowledge
    ? newestPerTopic(artifacts.filter((a) => included(a, settings)))
    : [];

  const sorted = kept.sort(compareArtifacts);
  const titles = new Map(sorted.map((artifact) => [artifact.id, artifact.title]));

  const sharedNotes = settings.profile && settings.portableNotes ? notes.map(portableNote) : [];

  return redactSecrets({
    schema_version: 1,
    record_type: 'codeberg_portable_memory',
    generated_at: now.toISOString(),
    repositories: newestCommits(sorted),
    entries: sorted.map((artifact) => portableEntry(artifact, titles)),
    notes: sharedNotes.sort((a, b) => b.updated_at.localeCompare(a.updated_at)),
  });
}

function included(artifact: KnowledgeArtifact, settings: LearningSettings): boolean {
  return (
    artifact.status === 'active' && !artifact.merged_into && settings.categories[artifact.category]
  );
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

function compareArtifacts(a: KnowledgeArtifact, b: KnowledgeArtifact): number {
  const category =
    KNOWLEDGE_CATEGORIES.indexOf(a.category) - KNOWLEDGE_CATEGORIES.indexOf(b.category);
  if (category) return category;

  const confidence =
    CONFIDENCE_ORDER.indexOf(a.confidence) - CONFIDENCE_ORDER.indexOf(b.confidence);
  if (confidence) return confidence;

  return b.updated_at.localeCompare(a.updated_at);
}

function portableEntry(artifact: KnowledgeArtifact, titles: Map<string, string>): PortableEntry {
  const facts = (artifact.claims ?? []).map((claim) => ({
    statement: claim.statement,
    excerpts: claim.evidence.map(({ repo, path, symbol, quote }) => ({
      repo,
      path,
      ...(symbol ? { symbol } : {}),
      quote,
    })),
  }));

  const related = (artifact.related_ids ?? []).flatMap((id) => titles.get(id) ?? []);

  return {
    id: artifact.id,
    category: artifact.category,
    title: artifact.title,
    confidence: artifact.confidence,
    provenance:
      artifact.verification === 'user' || !facts.length ? 'user_confirmed' : 'source_verified',
    facts,
    ...(facts.length ? {} : { text: artifact.body.trim() }),
    related,
    updated_at: artifact.updated_at,
  };
}

function portableNote(note: ProfileNote): PortableNote {
  return { kind: note.kind, statement: note.statement, updated_at: note.updated_at };
}

function newestCommits(artifacts: KnowledgeArtifact[]): Record<string, string> {
  const commits: Record<string, string> = {};
  const oldestFirst = [...artifacts].sort((a, b) => a.updated_at.localeCompare(b.updated_at));

  for (const artifact of oldestFirst) Object.assign(commits, artifact.source_commits);

  return Object.fromEntries(Object.entries(commits).sort(([a], [b]) => a.localeCompare(b)));
}
