import type { KnowledgeCategory, KnowledgeConfidence } from '../types.js';
import type { ProfileKind } from '../profile/types.js';

/** Where an entry's truth comes from: quoted source, or a person who confirmed it. */
export type PortableProvenance = 'source_verified' | 'user_confirmed';

export interface PortableExcerpt {
  repo: string;
  path: string;
  symbol?: string;
  /** Verbatim source text; the only code a reader without repository access can see. */
  quote: string;
}

export interface PortableFact {
  statement: string;
  excerpts: PortableExcerpt[];
}

export interface PortableEntry {
  id: string;
  category: KnowledgeCategory;
  title: string;
  confidence: KnowledgeConfidence;
  provenance: PortableProvenance;
  facts: PortableFact[];
  /** Kept only for entries without quoted facts, such as procedures and confirmed answers. */
  text?: string;
  /** Titles of related entries in the same pack. */
  related: string[];
  updated_at: string;
}

export interface PortableNote {
  kind: ProfileKind;
  statement: string;
  updated_at: string;
}

/** A self-contained snapshot of confirmed memory for agents that cannot read the codebase. */
export interface PortableMemoryPack {
  schema_version: 1;
  record_type: 'codeberg_portable_memory';
  generated_at: string;
  /** Repository name to the newest commit an entry was verified against. */
  repositories: Record<string, string>;
  entries: PortableEntry[];
  notes: PortableNote[];
}

export type PortableFormat = 'markdown' | 'json';
