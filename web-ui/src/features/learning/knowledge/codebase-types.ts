import type { RepositoryVersion } from '@/features/learning/settings/learning-types';

/** What one study of the codebase produced. */
export interface CodebaseStudyResult {
  notes: string;
  /** Files the study read, so a later chat knows where the notes came from. */
  files: string[];
  outputTokens: number;
  model?: string;
}

/** Runs one bounded, read-only study of the project's code. */
export interface CodebaseStudyRuntime {
  study(signal: AbortSignal): Promise<CodebaseStudyResult>;
}

export interface CodebaseLearningsRecord {
  status: 'idle' | 'studying' | 'ready' | 'failed';
  updated_at: string;
  /** When the saved notes were written; a failed re-study keeps the earlier notes. */
  studied_at?: string;
  repositories?: RepositoryVersion[];
  notes?: string;
  files?: string[];
  output_tokens?: number;
  model?: string;
  error?: string;
}

/** The record as the Settings page reads it. */
export interface CodebaseLearningsStatus extends CodebaseLearningsRecord {
  /** Whether this Codeberg can run studies (the web app with a learning model). */
  available: boolean;
  active: boolean;
}
