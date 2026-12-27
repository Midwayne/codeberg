import { HistoryIndex, type HistoryPlan, historyWorker } from './history-native.js';
import type { ModelMessage } from 'ai';
import { readFile, readdir } from 'node:fs/promises';
import { join } from 'node:path';

import { type FitOptions, fitHistory, historyArchivesResolve, totalTokens } from './history.js';
import { recentHistoryStart } from './history-recent.js';
import { writeJsonAtomic } from './fs.js';
import type { ContextStore } from './context/store.js';
import { hash, prefixHashes } from './message-fingerprint.js';

interface Checkpoint {
  version: 1;
  count: number;
  hash: string;
  marker: ModelMessage & { role: 'user'; content: string };
}

/** Content-addressed checkpoints are safe to share only for an identical prefix
 *  and model/summary policy, under the same project's private context root. */
export class HistoryCheckpoints {
  private readonly pending = new Map<string, Promise<ModelMessage[]>>();

  private readonly index: HistoryIndex;

  constructor(private readonly store: ContextStore) {
    this.index = new HistoryIndex(store.root);
  }

  fit(messages: ModelMessage[], options: FitOptions, policy: string): Promise<ModelMessage[]> {
    const key = hash(`${policy}:${options.budget}:${options.keepRecent}`);

    // Independently cancellable turns must not share a live summarizer signal.
    if (options.abortSignal) return this.run(messages, options, key);

    const hashes = prefixHashes(messages);
    const request = `${key}:${hashes.at(-1) ?? ''}`;
    const existing = this.pending.get(request);
    if (existing) return existing;

    const operation = this.run(messages, options, key, hashes).finally(() => {
      this.pending.delete(request);
    });
    this.pending.set(request, operation);

    return operation;
  }

  private async run(messages: ModelMessage[], options: FitOptions, key: string, hashes?: string[]) {
    const directory = join(this.store.root, 'checkpoints', key);
    const files = new Set(await readdir(directory).catch(() => [] as string[]));
    options.abortSignal?.throwIfAborted();

    // With nothing to restore or send to a worker, a fitting transcript
    // needs no content keys. Attachments can be much larger than their text.
    let plan: HistoryPlan | undefined;
    if (!hashes && !files.size && !historyWorker(messages, options)) {
      const total = totalTokens(messages);
      if (total <= options.budget) return messages;

      plan = { total, split: recentHistoryStart(messages, options.budget, options.keepRecent) };
    }

    hashes ??= prefixHashes(messages);
    const saved = files.size ? await this.load(directory, files, hashes) : undefined;
    const restored = saved ? [saved.marker, ...messages.slice(saved.count)] : messages;
    if (!saved && !plan) plan = await this.index.plan(restored, hashes, options, key);

    const fitted = await fitHistory(restored, options, plan);
    if (fitted === restored || fitted[0]?.role !== 'user' || typeof fitted[0].content !== 'string') {
      return fitted;
    }

    const removed = restored.length - fitted.length + 1;
    const count = saved ? saved.count + removed - 1 : removed;
    const hash = hashes[count - 1];
    if (!hash || count <= 0 || !fitted[0].content.includes('<history_file>')) return fitted;

    const record: Checkpoint = { version: 1, count, hash, marker: fitted[0] as Checkpoint['marker'] };
    try {
      await writeJsonAtomic(join(directory, `${hash}.json`), record);
    } catch {
      // A full/read-only disk must not prevent a successfully compacted chat.
    }

    return fitted;
  }

  private async load(directory: string, files: Set<string>, hashes: string[]): Promise<Checkpoint | undefined> {
    for (let index = hashes.length - 1; index >= 0; index--) {
      const hash = hashes[index]!;
      if (!files.has(`${hash}.json`)) continue;

      try {
        const saved = JSON.parse(await readFile(join(directory, `${hash}.json`), 'utf8')) as Checkpoint;
        if (!validCheckpoint(saved, hash, index + 1)) continue;

        if (!historyArchivesResolve(saved.marker.content, (file) => this.store.resolve(file))) continue;

        return saved;
      } catch {
        // Corrupt/incomplete records are cache misses; the original chat survives.
      }
    }

    return undefined;
  }
}

function validCheckpoint(record: Checkpoint, hash: string, count: number): boolean {
  return record?.version === 1 && record.hash === hash && record.count === count &&
    record.marker?.role === 'user' && typeof record.marker.content === 'string' &&
    (record.marker.content.startsWith('<conversation_summary>') ||
      /^\[\d+ earlier message\(s\) omitted/.test(record.marker.content));
}
