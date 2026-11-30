import type { UIMessage, UIMessageChunk } from 'ai';
import type { ToolObservation } from '../../core/runs/tools.js';
import type { ResolvedModelSelection } from '../chat-routes.js';
import type { RunJournal } from './journal.js';
import { HttpError } from '../../core/http-error.js';

type RunStatus = 'running' | 'completed' | 'stopped' | 'failed' | 'interrupted';

export interface RunInput {
  chatId: string;
  requestId: string;
  messages: UIMessage[];
  /** Ordered ids of the full history when `messages` carries only what the server may lack. */
  history?: string[];
  selection?: ResolvedModelSelection;
  trigger?: string;
}

export interface RunRecord extends Omit<RunInput, 'messages' | 'history'> {
  /** The history this run answered. Held only while needed; read it with `runHistory`. */
  messages?: UIMessage[];
  /** Hashes of that history in the chat's shared message folder, as saved in `run.json`. */
  messageRefs?: string[];
  id: string;
  fingerprint: string;
  status: RunStatus;
  createdAt: number;
  finishedAt?: number;
  error?: string;
}

/** A journaled tool call, exactly as the agent records it. */
type ToolEntry = ToolObservation;

export type JournalEntry = ToolEntry | { kind: 'chunk'; chunk: UIMessageChunk };

export interface SearchRun {
  record: RunRecord;
  journal: RunJournal;
  events: UIMessageChunk[];
  tools: ToolEntry[];
  controller: AbortController;
  listeners: Set<() => void>;
  done: Promise<void>;
  settled?: boolean;
}

export type ChatGenerator = (options: {
  messages: UIMessage[];
  selection?: ResolvedModelSelection;
  signal: AbortSignal;
  runId: string;
}) => Promise<{ stream: ReadableStream<UIMessageChunk>; close?: () => Promise<void> }>;

export class RunError extends HttpError {}
