import { join } from 'node:path';
import { hash } from '../../core/message-fingerprint.js';
import type { WebSessionStore } from '../sessions/store.js';
import { RunJournal } from './journal.js';
import type { RunInput, SearchRun } from './types.js';

export interface ActiveRun extends SearchRun {
  admission?: Promise<void>;
}

export function runId(chatId: string, requestId: string): string {
  return hash(`${chatId}:${requestId}`).slice(0, 32);
}

/** Fingerprint the compact request before restoring its full history. */
export function requestFingerprint({ messages, trigger, history }: RunInput): string {
  return hash(JSON.stringify(history ? [messages, trigger, history] : [messages, trigger]));
}

/** Never attach a reconnecting reader to a run that could still be discarded. */
export async function admittedRun(run: ActiveRun): Promise<SearchRun | undefined> {
  try {
    await run.admission;
    return run;
  } catch {
    return undefined;
  }
}

export function beginAdmission(
  sessions: WebSessionStore,
  input: RunInput,
  id: string,
  fingerprint: string,
): ActiveRun {
  const journal = new RunJournal(join(sessions.dir, '.runs', input.chatId, id));
  const run: ActiveRun = {
    record: { ...input, id, fingerprint, status: 'running', createdAt: Date.now() },
    journal,
    events: [],
    tools: [],
    controller: new AbortController(),
    listeners: new Set(),
    done: Promise.resolve(),
  };

  run.admission = persistAdmission(sessions, run, input);

  return run;
}

async function persistAdmission(sessions: WebSessionStore, run: SearchRun, input: RunInput): Promise<void> {
  try {
    await run.journal.create(run.record);
    await sessions.upsert({ id: input.chatId, messages: input.messages, serverRunId: run.record.id });
  } catch (error) {
    await run.journal.discard();
    throw error;
  }
}
