import { completeLines, JournalPayloads, type Pending } from './payloads.js';
import { hash } from '../../core/message-fingerprint.js';
import { readJournalContent } from './content.js';
import { mkdir, open, readFile, rm, rmdir, unlink, utimes, type FileHandle } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import type { UIMessage } from 'ai';
import { ifMissing, writeAtomic, writeJsonAtomic } from '../../core/fs.js';
import type { JournalEntry, RunRecord } from './types.js';

const MAX_JOURNAL_BYTES = 32 * 1024 * 1024;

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

  private readonly payloads: JournalPayloads;
  constructor(readonly directory: string) {
    this.payloads = new JournalPayloads(directory);
  }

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

    if (record.messageRefs !== undefined && !Array.isArray(record.messageRefs)) {
      throw new Error('Invalid journal message list');
    }

    const messages: UIMessage[] = [];

    for (const reference of record.messageRefs ?? []) {
      const json = await readJournalContent(this.messagesDir, reference, 'message');

      messages.push(JSON.parse(json) as UIMessage);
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
      const reference = hash(json);
      const path = join(this.messagesDir, `${reference}.json`);
      const now = new Date();
      // Reuse the content-addressed file. History reads verify its bytes.
      if (!(await utimes(path, now, now).then(() => true, ifMissing(false)))) {
        await writeAtomic(path, json);
        this.created.push(path);
      }

      refs.push(reference);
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
      // Collect sibling tool starts before the first write. Each still waits for sync.
      this.flushing ??= Promise.resolve().then(() => this.flush());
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
      await this.file.writeFile(await this.payloads.encode(batch));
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

    const lines = await completeLines(this.directory);
    const decoded = await this.payloads.decode(lines);
    this.bytes = decoded.bytes;

    return { record: await this.compact(JSON.parse(json) as RunRecord), entries: decoded.entries };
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
