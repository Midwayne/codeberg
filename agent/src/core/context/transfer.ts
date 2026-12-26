import { AsyncLocalStorage } from 'node:async_hooks';
import { randomBytes } from 'node:crypto';
import { appendFile, link, mkdir, readFile, rm } from 'node:fs/promises';
import { join } from 'node:path';

import { codebergHome } from '../paths.js';
import { safeSegment, type ContextStore } from './store.js';

type Scope = { name: string; store: ContextStore; limit: number };
type Budget = { ticket: string; limit: number };
export type Transfer = {
  digest: string;
  chars: number;
  bytes: number;
  head: string;
  tail: string;
  count?: number;
  evidence: unknown[];
};

export const outputScope = new AsyncLocalStorage<Scope>();

/** Raw consumers such as run_script must never see previews for nested calls. */
export async function transfer(
  name: string,
  send: (budget?: Budget) => Promise<{ result: unknown; spill?: Transfer }>,
) {
  const scope = outputScope.getStore();
  if (!scope || scope.name !== name || !process.env.CODEBERG_AGENT_WORKER) return send();

  const ticket = randomBytes(16).toString('hex');
  const parent = join(codebergHome(), '.transfers');
  const directory = join(parent, ticket);
  try {
    await mkdir(parent, { recursive: true, mode: 0o700 });
    await mkdir(directory, { mode: 0o700 });
  } catch {
    return send();
  }

  try {
    const response = await send({ ticket, limit: scope.limit });
    if (!response.spill) return response;
    const spill = response.spill;
    const path = join(directory, 'body');
    const file = await publish(scope, path, spill.digest);
    const count = spill.count == null ? '' : `; result_count=${spill.count}`;
    const preview = [
      `[spilled to ${file} — ${spill.chars} chars${count}; the middle is only in that file]`,
      '<head>', spill.head, '</head>', '<tail>', spill.tail, '</tail>',
      'Use context_grep or context_read on that file before answering from the omitted middle.',
    ].join('\n');

    return { result: preview, spill };
  } finally {
    await rm(directory, { force: true, recursive: true }).catch(() => undefined);
  }
}

async function publish({ store, name }: Scope, source: string, digest: string) {
  if (!/^[0-9a-f]{64}$/.test(digest)) throw new Error('Invalid transfer digest');
  const directory = join(store.root, 'tools');
  const file = join(directory, safeSegment(name) + '-' + digest.slice(0, 16) + '.txt');
  await mkdir(directory, { recursive: true });
  try {
    await link(source, file);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'EEXIST') return file;

    return store.writeToolOutput(name, await readFile(source, 'utf8'));
  }

  await appendFile(join(directory, 'INDEX.txt'), name + '\t' + file + '\n', 'utf8');

  return file;
}
