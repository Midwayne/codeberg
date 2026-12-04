import type { CodebaseLearningsStatus } from '@agent/core/learning/codebase/types';
import { jsonInit, readJson } from './http';
export type { CodebaseLearningsStatus };

const PATH = '/api/learning/codebase';

export async function loadCodebaseLearnings(api: typeof fetch): Promise<CodebaseLearningsStatus> {
  return readJson<CodebaseLearningsStatus>(await api(PATH, { cache: 'no-store' }), 'Could not load codebase learnings.');
}

export async function studyCodebase(api: typeof fetch): Promise<CodebaseLearningsStatus> {
  return readJson<CodebaseLearningsStatus>(await api(PATH, jsonInit('POST', {})), 'Could not start a codebase study.');
}

/** One line on what the study holds now. */
export function codebaseStatusText(status: CodebaseLearningsStatus): string {
  if (!status.available) return 'Studies run in the Codeberg app with a learning model chosen under Models.';
  if (status.status === 'studying') return 'Studying the code… This can take several minutes.';

  const studied = status.studied_at ? `Last studied ${new Date(status.studied_at).toLocaleString()}` : 'Not studied yet';
  const detail = status.notes ? ` · ${status.files?.length ?? 0} files read · ${status.output_tokens ?? 0} tokens` : '';
  const failed = status.status === 'failed' ? ` · Last study failed: ${status.error ?? 'unknown error'}` : '';

  return `${studied}${detail}${failed}`;
}
