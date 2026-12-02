import { ensureOk } from './http';

import { EXPORT_TYPES, type ExportType } from '@agent/core/learning/export-types';

export type { ExportType };

/** What each export holds. Keyed by every export type, so a new one cannot be left out. */
const LABELS: Record<ExportType, string> = {
  'query-positive-negative': 'Retrieval examples with reviewed negatives',
  'openai-chat': 'Solved answers (chat format)',
  preference: 'Preference pairs',
  eval: 'Held-out evaluation examples',
  embedding: 'Retrieval examples (embedding)',
  knowledge: 'Saved knowledge',
};

export const EXPORT_OPTIONS = EXPORT_TYPES.map((type) => ({ type, label: LABELS[type] }));

/** Download one approved dataset as JSONL. */
export async function downloadDataset(type: ExportType, api: typeof fetch): Promise<void> {
  const response = await api(`/api/learning/export?type=${type}`, { cache: 'no-store' });
  await ensureOk(response);

  const url = URL.createObjectURL(await response.blob());
  const link = document.createElement('a');
  link.href = url;
  link.download = datasetFileName(response.headers.get('Content-Disposition'), type);
  link.click();

  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** The dated name the server chose, falling back to the dataset type. */
export function datasetFileName(disposition: string | null, type: ExportType): string {
  return /filename="([^"]+)"/.exec(disposition ?? '')?.[1] ?? `codeberg-${type}.jsonl`;
}
