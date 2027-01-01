import { readFile } from 'node:fs/promises';
import { LineCounter, parseDocument } from 'yaml';

import { isMissing } from './fs.js';

/** The user's models.yml catalog, parsed: missing when the file does not exist. */
export type ModelsFile = { missing: true } | { missing: false; root: unknown };

/** Reads and parses models.yml once so the model and decision catalogs can share it. */
export async function readModelsFile(path: string): Promise<ModelsFile> {
  let raw: string;
  try {
    raw = await readFile(path, 'utf8');
  } catch (error) {
    if (!isMissing(error)) throw error;

    return { missing: true };
  }

  return parseModelsFile(raw);
}

export function parseModelsFile(raw: string): ModelsFile {
  // Parser messages can include a snippet of the user's configuration.
  const lineCounter = new LineCounter();
  const document = parseDocument(raw, { uniqueKeys: true, prettyErrors: false, lineCounter });
  const error = document.errors[0];

  if (error) {
    const { line, col } = lineCounter.linePos(error.pos[0]);
    throw new Error(`invalid models.yml: ${error.code} at line ${line}, column ${col}`);
  }

  try {
    return { missing: false, root: document.toJS() };
  } catch {
    throw new Error('invalid models.yml: check YAML aliases and references');
  }
}
