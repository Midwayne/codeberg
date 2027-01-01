import type { UIMessage } from 'ai';

import type { ToolObservation } from '../core/runs/tools.js';
import type { ReasoningEffort } from '../core/types.js';
import type { UsageKind } from '../core/usage.js';
import type { ResolvedModelSelection } from '../web/chat-routes.js';

export const MAX_BYTES = 1024 * 1024;
export const VERSION = 1;

export type AuxiliaryTask =
  | { kind: 'title'; messages: UIMessage[]; selection?: ResolvedModelSelection }
  | { kind: 'theme'; prompt: string; animated?: boolean; base?: unknown; selection?: ResolvedModelSelection }
  | {
    kind: 'generate';
    prompt: string;
    system?: string;
    maxOutputTokens?: number;
    model?: string;
    reasoning?: ReasoningEffort;
  };

export interface StartCommand {
  version: typeof VERSION;
  op: 'start';
  id: number;
  prompt?: string;
  projectId?: string;
  chatId?: string;
  runId?: string;
  messages?: UIMessage[];
  selection?: ResolvedModelSelection;
  daemonUrl?: string;
  home?: string;
  task?: AuxiliaryTask;
}

export interface CancelCommand {
  version: typeof VERSION;
  op: 'cancel';
  id: number;
}

export interface ShutdownCommand {
  version: typeof VERSION;
  op: 'shutdown';
  id?: number;
}

export type Command = StartCommand | CancelCommand | ShutdownCommand;

export interface UsageMetric {
  model: string;
  key?: string;
  kind: UsageKind;
  inputTokens: number | null;
  outputTokens: number | null;
  cacheReadTokens: number | null;
  cacheWriteTokens: number | null;
  costUsd: number | null;
}

export type Reply =
  | { type: 'ready' }
  | { type: 'shutdown' }
  | { type: 'event'; id: number; data: unknown }
  | { type: 'tool'; id: number; data: ToolObservation }
  | { type: 'usage'; id: number; data: UsageMetric }
  | { type: 'rejected'; id: number; code: 'busy' | 'stale_id' | 'closed' }
  | { type: 'end'; id: number; status: 'completed' | 'cancelled' | 'failed'; error?: string };
