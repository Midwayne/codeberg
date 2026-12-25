import { LocalWorker } from '../../local-worker.js';
import { readdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { EXTRACTION_VERSION } from '../dataset-extract.js';
import { interactionRevisions } from '../revision.js';
import type { DatasetExample } from './records.js';
import type { DatasetStoreState } from './state.js';

export function path(state: DatasetStoreState, bucket: string, id: string): string {
  return join(state.store.root, 'datasets', bucket, `${id}.json`);
}

export async function list(
  state: DatasetStoreState,
  bucket: 'candidates' | 'eval' | 'training' | 'dismissed',
): Promise<DatasetExample[]> {
  const dir = join(state.store.root, 'datasets', bucket);
  let files: string[];
  try {
    files = (await readdir(dir)).filter((file) => file.endsWith('.json'));
  } catch {
    return [];
  }

  const binary = process.env.CODEBERG_AGENT_WORKER;
  if (binary && files.length >= 64) {
    const worker = new LocalWorker(dir, binary);
    try {
      const rows: DatasetExample[] = [];
      for (let i = 0; i < files.length; i += 128) {
        const page = await worker.request<string[]>({ op: 'dataset', files: files.slice(i, i + 128) });
        for (const raw of page) rows.push(JSON.parse(raw));
      }

      return rows;
    } catch {
      // Oversized pages and incomplete files retain per-file recovery below.
    }
  }

  const examples: DatasetExample[] = [];
  for (const file of files) {
    try {
      examples.push(JSON.parse(await readFile(join(dir, file), 'utf8')) as DatasetExample);
    } catch {
      /* ignore incomplete legacy files */
    }
  }

  return examples;
}

export async function active(
  state: DatasetStoreState,
  split: 'eval' | 'training',
): Promise<DatasetExample[]> {
  const revisions = interactionRevisions(await state.store.events());

  return (await list(state, split)).filter(
    (row) =>
      row.extraction_version === EXTRACTION_VERSION &&
      row.source_revision === revisions.get(row.source_interaction_id),
  );
}
