import type { UIMessage } from 'ai';

import { isRecord } from '../core/record.js';
import type { ReasoningEffort } from '../core/types.js';
import type { ResolvedModelSelection } from '../web/chat-routes.js';
import {
  MAX_BYTES,
  VERSION,
  type AuxiliaryTask,
  type Command,
  type Reply,
  type StartCommand,
} from './types.js';

export {
  MAX_BYTES,
  VERSION,
  type AuxiliaryTask,
  type CancelCommand,
  type Command,
  type Reply,
  type ShutdownCommand,
  type StartCommand,
  type UsageMetric,
} from './types.js';

export function encode(reply: Reply, maxBytes = MAX_BYTES): Buffer {
  const json = JSON.stringify({ version: VERSION, ...reply });
  if (Buffer.byteLength(json) > maxBytes) throw new Error('frame_too_large');

  return Buffer.from(json + '\n');
}

function validId(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value > 0;
}

function optionalString(record: Record<string, unknown>, key: string): string | undefined {
  const value = record[key];
  if (value === undefined) return undefined;
  if (typeof value !== 'string') throw new Error('invalid_frame');

  return value;
}

function parseMessages(value: unknown): UIMessage[] {
  if (!Array.isArray(value)) throw new Error('invalid_frame');

  for (const item of value) {
    if (!isRecord(item) || typeof item.role !== 'string') throw new Error('invalid_frame');
  }

  return value as UIMessage[];
}

function parseSelection(value: unknown): ResolvedModelSelection {
  if (!isRecord(value)) throw new Error('invalid_frame');
  if (typeof value.model !== 'string' && typeof value.key !== 'string') throw new Error('invalid_frame');

  return value as unknown as ResolvedModelSelection;
}

function parseTask(value: unknown): AuxiliaryTask {
  if (!isRecord(value) || typeof value.kind !== 'string') throw new Error('invalid_frame');

  if (value.kind === 'title') {
    const task: AuxiliaryTask = { kind: 'title', messages: parseMessages(value.messages) };
    if (value.selection !== undefined) task.selection = parseSelection(value.selection);

    return task;
  }

  if (value.kind === 'theme') {
    if (typeof value.prompt !== 'string') throw new Error('invalid_frame');

    const task: AuxiliaryTask = { kind: 'theme', prompt: value.prompt };
    if (typeof value.animated === 'boolean') task.animated = value.animated;
    if (value.base !== undefined) task.base = value.base;
    if (value.selection !== undefined) task.selection = parseSelection(value.selection);

    return task;
  }

  if (value.kind === 'generate' && typeof value.prompt === 'string') {
    return parseGenerateTask(value);
  }

  throw new Error('invalid_frame');
}

function parseGenerateTask(value: Record<string, unknown>): Extract<AuxiliaryTask, { kind: 'generate' }> {
  const task: Extract<AuxiliaryTask, { kind: 'generate' }> = { kind: 'generate', prompt: value.prompt as string };
  const system = optionalString(value, 'system');
  const model = optionalString(value, 'model');
  const reasoning = optionalString(value, 'reasoning');

  if (system !== undefined) task.system = system;
  if (model !== undefined) task.model = model;
  if (reasoning !== undefined) task.reasoning = reasoning as ReasoningEffort;

  if (value.maxOutputTokens !== undefined) {
    if (!validId(value.maxOutputTokens)) throw new Error('invalid_frame');

    task.maxOutputTokens = value.maxOutputTokens;
  }

  return task;
}

function parseStart(value: Record<string, unknown>, id: number): StartCommand {
  const command: StartCommand = { version: VERSION, op: 'start', id };
  const prompt = optionalString(value, 'prompt');

  if (prompt !== undefined) command.prompt = prompt;
  if (value.messages !== undefined) command.messages = parseMessages(value.messages);
  if (value.task !== undefined) command.task = parseTask(value.task);

  if (command.prompt === undefined && command.messages === undefined && command.task === undefined) {
    throw new Error('invalid_frame');
  }

  for (const field of ['projectId', 'chatId', 'runId', 'daemonUrl', 'home'] as const) {
    const parsed = optionalString(value, field);
    if (parsed !== undefined) command[field] = parsed;
  }

  if (value.selection !== undefined) command.selection = parseSelection(value.selection);

  return command;
}

function parse(bytes: Uint8Array): Command {
  let value: unknown;

  try {
    const text = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
    value = JSON.parse(text);
  } catch {
    throw new Error('invalid_frame');
  }

  if (!isRecord(value) || value.version !== VERSION) throw new Error('invalid_frame');

  if (value.op === 'shutdown') {
    if (value.id !== undefined && !validId(value.id)) throw new Error('invalid_frame');

    return value.id === undefined
      ? { version: VERSION, op: 'shutdown' }
      : { version: VERSION, op: 'shutdown', id: value.id };
  }

  if (!validId(value.id)) throw new Error('invalid_frame');

  if (value.op === 'cancel') return { version: VERSION, op: 'cancel', id: value.id };
  if (value.op === 'start') return parseStart(value, value.id);

  throw new Error('invalid_frame');
}

/** Limit the unfinished line before decoding, including when no newline ever arrives. */
export async function* commands(
  input: AsyncIterable<Buffer> | Iterable<Buffer>,
  maxBytes = MAX_BYTES,
): AsyncGenerator<Command> {
  const parts: Buffer[] = [];
  let size = 0;

  for await (const chunk of input) {
    let offset = 0;

    while (offset < chunk.length) {
      const newline = chunk.indexOf(10, offset);
      const end = newline === -1 ? chunk.length : newline;
      const sliceLen = end - offset;

      if (size + sliceLen > maxBytes) throw new Error('frame_too_large');

      if (sliceLen > 0) {
        parts.push(chunk.subarray(offset, end));
        size += sliceLen;
      }

      if (newline === -1) break;

      const frame = parts.length === 1 ? parts[0]! : Buffer.concat(parts, size);
      parts.length = 0;
      size = 0;

      yield parse(frame);
      offset = newline + 1;
    }
  }

  if (size !== 0) throw new Error('invalid_frame');
}
