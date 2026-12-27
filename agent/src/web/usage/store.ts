import { randomUUID } from 'node:crypto';
import { mkdir, open } from 'node:fs/promises';
import { join } from 'node:path';
import type { UsageRecord } from '../../core/usage.js';
import { codebergHome } from '../../core/paths.js';
import { appendDurable, ifMissing } from '../../core/fs.js';

/** Separate from saved chats: cleanup and branching cannot erase or duplicate spend. */
export class UsageStore {
  private writing: Promise<void> = Promise.resolve();
  failedWrites = 0;

  constructor(readonly directory = join(codebergHome(), 'usage')) {}

  async record(input: Omit<UsageRecord, 'id' | 'timestamp'> & { timestamp?: number }): Promise<void> {
    const row: UsageRecord = { ...input, id: randomUUID(), timestamp: input.timestamp ?? Date.now() };
    const month = new Date(row.timestamp).toISOString().slice(0, 7);
    const writing = this.writing.then(async () => {
      await mkdir(this.directory, { recursive: true, mode: 0o700 });
      await appendDurable(join(this.directory, `${month}.jsonl`), row);
    });

    this.writing = writing.catch(() => undefined);
    try {
      await writing;
    } catch (error) {
      this.failedWrites++;

      throw error;
    }
  }

  async read(start: string, end: string): Promise<UsageRecord[]> {
    await this.writing;
    const from = Date.parse(start);
    const until = Date.parse(end);
    const rows: UsageRecord[] = [];
    const month = new Date(from);
    month.setUTCDate(1);

    while (month.getTime() < until) {
      const path = join(this.directory, `${month.toISOString().slice(0, 7)}.jsonl`);
      await readMonth(path, from, until, rows);
      month.setUTCMonth(month.getUTCMonth() + 1);
    }

    return rows.sort((a, b) => b.timestamp - a.timestamp);
  }
}

/** Parse every record to surface corruption, retaining only the requested range. */
async function readMonth(path: string, from: number, until: number, rows: UsageRecord[]): Promise<void> {
  const file = await open(path).catch(ifMissing(undefined));
  if (!file) return;

  try {
    // Limit the read to the current size even if new calls are appended.
    const { size } = await file.stat();
    if (!size) return;

    const stream = file.createReadStream({ encoding: 'utf8', end: size - 1 });
    let partial = '';

    for await (const chunk of stream) {
      const lines = (chunk as string).split('\n');
      lines[0] = partial + lines[0];
      partial = lines.pop()!;

      for (const line of lines) {
        if (line) collect(line);
      }
    }

    if (partial) collect(partial);
  } finally {
    await file.close();
  }

  function collect(line: string) {
    const row = JSON.parse(line) as UsageRecord;
    if (row.timestamp >= from && row.timestamp < until) rows.push(row);
  }
}
