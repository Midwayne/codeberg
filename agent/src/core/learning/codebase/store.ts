import { join } from 'node:path';

import { writeJsonAtomic } from '../../fs.js';
import { readJsonFile } from '../json-file.js';
import type { CodebaseLearningsRecord } from './types.js';

const FILE = 'codebase-learnings.json';

/** One record per project, beside its other learning data. */
export class CodebaseLearningsStore {
  constructor(private readonly root: string) {}

  async read(): Promise<CodebaseLearningsRecord> {
    const read = await readJsonFile(join(this.root, FILE));
    if (!read || read.corrupt || !isRecord(read.value)) return { status: 'idle', updated_at: '' };

    return read.value;
  }

  async write(record: CodebaseLearningsRecord): Promise<void> {
    await writeJsonAtomic(join(this.root, FILE), record);
  }
}

function isRecord(value: unknown): value is CodebaseLearningsRecord {
  const record = value as Partial<CodebaseLearningsRecord> | null;

  return Boolean(record) && typeof record === 'object' &&
    ['idle', 'studying', 'ready', 'failed'].includes(record!.status ?? '') &&
    (record!.notes === undefined || typeof record!.notes === 'string');
}
