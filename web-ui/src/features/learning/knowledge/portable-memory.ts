import { ensureOk, readJson } from '@/shared/api/http';

export type PortableFormat = 'markdown' | 'json';

/** Download the project's memory pack for agents that cannot read the codebase. */
export async function downloadPortableMemory(format: PortableFormat, api: typeof fetch): Promise<void> {
  const response = await api(`/api/learning/portable?format=${format}`, { cache: 'no-store' });
  await ensureOk(response);

  const url = URL.createObjectURL(await response.blob());
  const link = document.createElement('a');
  link.href = url;
  link.download = downloadName(response.headers.get('Content-Disposition'), format);
  link.click();

  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** The dated name the server chose, falling back to a plain one. */
export function downloadName(disposition: string | null, format: PortableFormat): string {
  const named = /filename="([^"]+)"/.exec(disposition ?? '')?.[1];

  return named ?? `codeberg-memory.${format === 'json' ? 'json' : 'md'}`;
}

export interface PortableStatus {
  entries: number;
  notes: number;
  pending: number;
  /** Set while findings wait and porting stopped on an error. */
  stalled?: { error: string; outage: boolean };
  skipped: number;
  learning_model: boolean;
  generated_at: string;
  markdown_path: string;
  json_path: string;
}

export async function loadPortableStatus(api: typeof fetch): Promise<PortableStatus> {
  const response = await api('/api/learning/portable/status', { cache: 'no-store' });

  return readJson<PortableStatus>(response);
}
