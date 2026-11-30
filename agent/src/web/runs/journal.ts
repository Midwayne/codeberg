import { createHash } from 'node:crypto';
import { mkdir, open, readFile, rm, rmdir, unlink, utimes, type FileHandle } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import type { UIMessage } from 'ai';
import { ifMissing, writeAtomic, writeJsonAtomic } from '../../core/fs.js';
import type { JournalEntry, RunRecord } from './types.js';

const MAX_JOURNAL_BYTES = 32 * 1024 * 1024;

type Pending = { line: string; bytes: number; resolve: () => void; reject: (error: unknown) => void };

/**
 * Each tool start/result and stream event is flushed before being acknowledged.
 * Appends that arrive while a sync is in flight share the next write and sync
 * (group commit), so a fast token stream is not bounded by one fsync per chunk.
 */
export class RunJournal {
  private queue: Pending[] = [];
  private flushing: Promise<void> | undefined;
  private file: FileHandle | undefined;
  /** After close, each append releases its file once written instead of holding it for the next one. */
  private closed = false;
  private bytes = 0;
  /** Message files this journal added, so a discarded admission leaves none behind. */
  private readonly created: string[] = [];

  constructor(readonly directory: string) {}

  async create(record: RunRecord): Promise<void> {
    await mkdir(this.directory, { recursive: true, mode: 0o700 });
    await this.save(record);
  }

  /**
   * Every run of a chat repeats the history before it, so each message is stored
   * once under `.runs/<chat id>/.messages/<sha256>.json` and `run.json` lists
   * their hashes. A long chat's runs then cost one copy of the chat, not one each.
   */
  async save(record: RunRecord): Promise<void> {
    record.messageRefs ??= record.messages ? await this.storeMessages(record.messages) : [];
    const { messages: _inline, ...stored } = record;

    await writeJsonAtomic(join(this.directory, 'run.json'), stored);
  }

  /** The run's history, read from the shared message folder unless it is already held. */
  async history(record: RunRecord): Promise<UIMessage[]> {
    if (record.messages) return record.messages;

    const messages: UIMessage[] = [];
    for (const hash of record.messageRefs ?? []) {
      messages.push(JSON.parse(await readFile(join(this.messagesDir, `${hash}.json`), 'utf8')) as UIMessage);
    }

    return messages;
  }

  private get messagesDir(): string {
    return join(dirname(this.directory), '.messages');
  }

  private async storeMessages(messages: UIMessage[]): Promise<string[]> {
    const refs: string[] = [];
    for (const message of messages) {
      const json = JSON.stringify(message);
      const hash = createHash('sha256').update(json).digest('hex');
      const path = join(this.messagesDir, `${hash}.json`);
      const now = new Date();
      // Content-addressed: an existing file already holds exactly this message.
      if (!(await utimes(path, now, now).then(() => true, ifMissing(false)))) {
        await writeAtomic(path, json);
        this.created.push(path);
      }

      refs.push(hash);
    }

    return refs;
  }

  /** Only discard an admission that failed before generation could start. */
  async discard(): Promise<void> {
    await this.close();
    await rm(this.directory, { recursive: true, force: true });
    await Promise.all(this.created.splice(0).map((path) => unlink(path).catch(() => undefined)));
    // Only succeeds when no other run of the chat still uses the folder.
    await rmdir(this.messagesDir).catch(() => undefined);
  }

  /** Finishes pending appends and releases the events file; a later append reopens it only while writing. */
  async close(): Promise<void> {
    this.closed = true;
    while (this.flushing) await this.flushing;

    await this.release();
  }

  private async release(): Promise<void> {
    const file = this.file;
    this.file = undefined;
    await file?.close();
  }

  append(entry: JournalEntry): Promise<void> {
    const line = JSON.stringify(entry) + '\n';

    return new Promise((resolve, reject) => {
      this.queue.push({ line, bytes: Buffer.byteLength(line), resolve, reject });
      this.flushing ??= this.flush();
    });
  }

  private async flush(): Promise<void> {
    while (this.queue.length > 0) {
      const accepted = this.admit(this.queue.splice(0));
      if (accepted.length > 0) await this.commit(accepted);
    }

    this.flushing = undefined;
  }

  /** Entries past the size limit are refused in order; the rest share one write. */
  private admit(batch: Pending[]): Pending[] {
    const accepted: Pending[] = [];
    let size = this.bytes;

    for (const entry of batch) {
      if (size + entry.bytes > MAX_JOURNAL_BYTES) {
        entry.reject(new Error('Search run reached its 32 MiB journal limit. Narrow the investigation.'));
        continue;
      }

      size += entry.bytes;
      accepted.push(entry);
    }

    return accepted;
  }

  private async commit(batch: Pending[]): Promise<void> {
    try {
      this.file ??= await open(join(this.directory, 'events.jsonl'), 'a', 0o600);
      await this.file.writeFile(batch.map((entry) => entry.line).join(''));
      await this.file.sync();
      if (this.closed) await this.release();
    } catch (error) {
      await this.file?.close().catch(() => undefined);
      this.file = undefined;
      for (const entry of batch) entry.reject(error);

      return;
    }

    for (const entry of batch) {
      this.bytes += entry.bytes;
      entry.resolve();
    }
  }

  async read(): Promise<{ record: RunRecord; entries: JournalEntry[] } | undefined> {
    const json = await readFile(join(this.directory, 'run.json'), 'utf8').catch(ifMissing(undefined));
    if (json === undefined) return undefined;

    const text = await readFile(join(this.directory, 'events.jsonl'), 'utf8').catch(ifMissing(undefined)) ?? '';
    this.bytes = Buffer.byteLength(text);
    const lines = text.split('\n');
    // Quarantine an incomplete final write before appending recovery observations.
    const tail = lines.pop();
    if (tail) {
      const file = await open(join(this.directory, 'events.jsonl'), 'r+');
      try {
        this.bytes -= Buffer.byteLength(tail);
        await file.truncate(this.bytes);
        await file.sync();
      } finally {
        await file.close();
      }
    }

    return { record: await this.compact(JSON.parse(json) as RunRecord), entries: lines.filter(Boolean).map((line) => JSON.parse(line)) };
  }

  /** Runs saved with their history inline are rewritten to reference the shared message folder. */
  private async compact(record: RunRecord): Promise<RunRecord> {
    if (!record.messages) return record;

    try {
      record.messageRefs = await this.storeMessages(record.messages);
      await this.save(record);
    } catch {
      // Still readable inline; the next read tries again.
      return record;
    }

    const { messages: _inline, ...compacted } = record;

    return compacted;
  }
}
