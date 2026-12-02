import type { KnowledgeCategory, KnowledgeConfidence } from '../types.js';
import type { ProfileKind } from '../profile/types.js';

/** What an entry helps a general-purpose agent do. */
export const PORTABLE_KINDS = ['concept', 'data', 'api', 'procedure', 'rule'] as const;

export type PortableKind = (typeof PORTABLE_KINDS)[number];

/** Where an entry's truth comes from: quoted source, or a person who confirmed it. */
export type PortableProvenance = 'source_verified' | 'user_confirmed';

export interface PortableField {
  /** A table column, API parameter, response field or enum, exactly as named. */
  name: string;
  meaning: string;
}

export interface PortableExample {
  description: string;
  /** A query, request or command an agent can adapt, such as SQL or an HTTP call. */
  text: string;
}

/** The parts the learning model writes; every identifier is checked against its input. */
export interface PortableContent {
  kind: PortableKind;
  title: string;
  summary: string;
  facts: string[];
  fields: PortableField[];
  steps: string[];
  examples: PortableExample[];
  caveats: string[];
}

export interface PortableSourceInfo {
  artifact_id: string;
  category: KnowledgeCategory;
  confidence: KnowledgeConfidence;
  provenance: PortableProvenance;
  /** Changes whenever the finding's content changes; a mismatch triggers a rewrite. */
  fingerprint: string;
  updated_at: string;
}

/** One finding rewritten for agents that cannot read the codebase. */
export interface PortableEntry extends PortableContent {
  schema_version: 1;
  source: PortableSourceInfo;
  written_at: string;
}

export interface PortableNote {
  kind: ProfileKind;
  statement: string;
  updated_at: string;
}

/** A self-contained snapshot of confirmed memory for agents that cannot read the codebase. */
export interface PortableMemoryPack {
  schema_version: 2;
  record_type: 'codeberg_portable_memory';
  generated_at: string;
  /** Repository name to the newest commit an included finding was verified against. */
  repositories: Record<string, string>;
  entries: PortableEntry[];
  notes: PortableNote[];
  /** Current findings waiting for the learning model to rewrite them; procedures never wait. */
  pending: number;
  /** Findings the learning model could not port; retried when they change. */
  skipped: number;
}

export type PortableFormat = 'markdown' | 'json';
