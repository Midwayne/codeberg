import { readFile } from 'node:fs/promises';

import { ifMissing, writeJsonAtomic } from '../../core/fs.js';
import type { JudgeSettings, ModelSelection, ModelSelections } from '../../core/model-types.js';
import { record } from '../../core/record.js';

import type { ModelWriter } from './writer.js';

export class InvalidSavedChoices extends Error {}

export async function readChoices(path: string) {
  const bytes = await readFile(path).catch(ifMissing(undefined));

  if (bytes === undefined) return { bytes, values: undefined };

  try {
    return { bytes, values: record(JSON.parse(bytes.toString('utf8'))) };
  } catch {
    throw new InvalidSavedChoices('Invalid model-settings.json. Repair the JSON or restore a backup.');
  }
}

function selection(previous: unknown, next: ModelSelection | null) {
  if (!next) return null;

  const fields = { ...record(previous) };
  // A stable key replaces the legacy wire name.
  delete fields.model;

  return { ...fields, ...next };
}

function switched(previous: unknown, next: JudgeSettings) {
  const fields = record(previous);

  return { ...fields, enabled: next.enabled, model: selection(fields?.model, next.model) };
}

/** Only the stored document can supply extensions. Client choices have already been validated. */
export function writeChoices(
  path: string,
  previous: Awaited<ReturnType<typeof readChoices>>,
  next: ModelSelections,
  writer?: ModelWriter,
) {
  const stored = previous.values;
  const document: Record<string, unknown> = {
    ...stored,
    chat: selection(stored?.chat, next.chat),
    learning: selection(stored?.learning, next.learning),
  };

  // Omitted roles may depend on a temporarily unavailable provider.
  if (next.summary !== undefined) document.summary = selection(stored?.summary, next.summary);
  if (next.judge) document.judge = switched(stored?.judge, next.judge);
  if (next.subagents) document.subagents = switched(stored?.subagents, next.subagents);
  if (next.decisions !== undefined) document.decisions = next.decisions;

  if (writer) return writer(previous.bytes, document);

  return writeJsonAtomic(path, document);
}
