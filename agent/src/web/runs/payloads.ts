import { ifMissing } from '../../core/fs.js';
import { open, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { LocalWorker } from '../../core/local-worker.js';
import { hash } from '../../core/message-fingerprint.js';
import type { JournalEntry } from './types.js';

export type Pending = { line: string; bytes: number; resolve: () => void; reject: (error: unknown) => void };

/** The journal still charges logical bytes so recovery stays bounded after deduplication. */
export class JournalPayloads {
  private worker?: LocalWorker;
  private readonly stored = new Set<string>();

  constructor(private readonly directory: string) {}

  async encode(batch: Pending[]) {
    const binary = process.env.CODEBERG_AGENT_WORKER;
    const lines = [];
    for (const entry of batch) {
      if (!binary || entry.bytes < 65536) {
        lines.push(entry.line);
        continue;
      }

      const event = JSON.parse(entry.line) as JournalEntry;
      if (event.kind !== 'tool' || event.state !== 'completed' || event.output === undefined) {
        lines.push(entry.line);
        continue;
      }

      const { output, ...base } = event;
      const payload = JSON.stringify(output);
      const outputRef = hash(payload);
      if (!this.stored.has(outputRef)) {
        this.worker ??= new LocalWorker(this.directory, binary);
        const written = await this.worker.request<string>({ op: 'payload', payload });
        if (written !== outputRef) throw new Error('Journal output digest mismatch');
        this.stored.add(outputRef);
      }

      lines.push(JSON.stringify({ ...base, outputRef }) + '\n');
    }

    return lines.join('');
  }

  async decode(lines: string[]) {
    const entries: JournalEntry[] = [];
    let bytes = 0;
    for (const line of lines) {
      if (!line) continue;
      const entry = JSON.parse(line);
      if (entry.kind === 'tool' && entry.outputRef !== undefined) {
        const { outputRef } = entry;
        if (typeof outputRef !== 'string' || !/^[0-9a-f]{64}$/.test(outputRef)) throw new Error('Invalid journal reference');
        const payload = await readFile(join(this.directory, '.outputs', outputRef), 'utf8');
        if (hash(payload) !== outputRef) throw new Error('Damaged journal payload');
        entry.output = JSON.parse(payload);
        delete entry.outputRef;
        bytes += Buffer.byteLength(JSON.stringify(entry)) + 1;
      } else {
        bytes += Buffer.byteLength(line) + 1;
      }
      entries.push(entry);
    }

    return { entries, bytes };
  }
}

export async function completeLines(directory: string) {
  const text = await readFile(join(directory, 'events.jsonl'), 'utf8').catch(ifMissing(undefined)) ?? '';
  const bytes = Buffer.byteLength(text);
  const lines = text.split('\n');
  // Quarantine an incomplete final write before appending recovery observations.
  const tail = lines.pop();
  if (tail) {
    const file = await open(join(directory, 'events.jsonl'), 'r+');
    try {
      await file.truncate(bytes - Buffer.byteLength(tail));
      await file.sync();
    } finally {
      await file.close();
    }
  }

  return lines;
}
