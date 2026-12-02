import { ensureOk } from './http';

export type PortableFormat = 'markdown' | 'json';

/** Download the project's memory pack for agents that cannot read the codebase. */
export async function downloadPortableMemory(format: PortableFormat, api: typeof fetch): Promise<void> {
  const response = await api(`/api/learning/portable?format=${format}`, { cache: 'no-store' });
  await ensureOk(response);

  const url = URL.createObjectURL(await response.blob());
  const link = document.createElement('a');
  link.href = url;
  link.download = `codeberg-memory.${format === 'json' ? 'json' : 'md'}`;
  link.click();

  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
