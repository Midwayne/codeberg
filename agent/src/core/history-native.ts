import type { ModelMessage } from 'ai';
import { LocalWorker } from './local-worker.js';
import type { FitOptions } from './history.js';
import { messageTokens } from './history-tokens.js';

interface AccountingRow {
  prefix: string;
  tokens: number;
  user: boolean;
}

export interface HistoryPlan {
  total: number;
  split: number;
}

export function historyWorker(messages: ModelMessage[], options: FitOptions) {
  if (messages.length < 32 || options.keepRecent !== undefined) return;

  return process.env.CODEBERG_AGENT_WORKER;
}

/** A failed or racing delta falls back to the existing in-process calculation. */
export class HistoryIndex {
  private previous?: { policy: string; rows: AccountingRow[] };
  private worker?: LocalWorker;

  constructor(private readonly root: string) {}

  async plan(messages: ModelMessage[], hashes: string[], options: FitOptions, policy: string) {
    const binary = historyWorker(messages, options);
    if (!binary) return;
    options.abortSignal?.throwIfAborted();

    const prior = this.previous?.policy === policy ? this.previous.rows : [];
    let offset = Math.min(hashes.length, prior.length);
    while (offset && prior[offset - 1].prefix !== hashes[offset - 1]) offset--;

    // Inference can outlast the idle worker. Keep only hashes and scalar
    // accounting so a cold restart never has to render old tool outputs.
    const rows = prior.slice(0, offset);
    for (let i = offset; i < messages.length; i++) {
      const message = messages[i];
      rows.push({ prefix: hashes[i], user: message.role === 'user', tokens: messageTokens(message) });
    }

    this.worker ??= new LocalWorker(this.root, binary);
    const send = (from: number) => this.worker!.request<HistoryPlan | null>({
      op: 'history', offset: from, base: hashes[from - 1], budget: options.budget,
      rows: rows.slice(from),
    });

    try {
      const result = await send(offset) ?? await send(0);
      this.previous = { policy, rows };

      return result ?? undefined;
    } catch {
      this.previous = undefined;

      return undefined;
    }
  }
}
