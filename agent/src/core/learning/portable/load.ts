import { HttpError } from '../../http-error.js';
import { portableActive, type LearningSettings } from '../preferences.js';
import type { ProfileStore } from '../profile/store.js';
import type { LearningStore } from '../store.js';
import { consolidatePortableMemory } from './consolidate.js';
import { renderPortableMarkdown } from './markdown.js';
import type { PortableFormat, PortableMemoryPack } from './types.js';

export const PORTABLE_DISABLED_MESSAGE =
  'Portable memory is off. Turn on Share memory with other agents in Settings → Learning.';

interface PortableSources {
  store: LearningStore;
  profile: ProfileStore;
  settings: LearningSettings;
}

/** Only current, source-fresh knowledge is shared; stale findings stay behind. */
export async function loadPortableMemory(sources: PortableSources): Promise<PortableMemoryPack> {
  if (!portableActive(sources.settings)) throw new HttpError(409, PORTABLE_DISABLED_MESSAGE);

  const [artifacts, notes] = await Promise.all([
    sources.store.currentKnowledgeArtifacts(),
    sources.profile.list(),
  ]);

  return consolidatePortableMemory(artifacts, notes, sources.settings);
}

export function formatPortableMemory(pack: PortableMemoryPack, format: PortableFormat): string {
  if (format === 'json') return `${JSON.stringify(pack, null, 2)}\n`;

  return renderPortableMarkdown(pack);
}

export function readPortableFormat(value: string | null | undefined): PortableFormat {
  if (!value || value === 'markdown' || value === 'md') return 'markdown';

  if (value === 'json') return 'json';

  throw new HttpError(400, 'format must be markdown or json');
}
