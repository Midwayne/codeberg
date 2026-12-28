import { closeBrowserSessions } from '../../core/browser/sessions.js';
import { sessionRunBytes } from './run-storage.js';
import { lstat, rm, unlink } from 'node:fs/promises';
import { join } from 'node:path';
import { blobDir } from './blobs.js';
import { metaPath } from './meta.js';
import { meta } from './reading.js';
import type { WebSessionStoreState } from './state.js';
import { serial } from './writing.js';
import { ifMissing } from '../../core/fs.js';
import { contextStatsPath } from './context-stats.js';
import { contextKeepsPath, forgetChatSelections } from '../../core/request-budget/selection.js';

export async function remove(state: WebSessionStoreState, id: string): Promise<void> {
  await serial(state, id, async () => {
    await closeBrowserSessions({ owner: join(state.dir, id) });

    // Each file goes on its own, so a chat whose record is already gone still loses its runs and stats.
    if (state.native) {
      await state.native.delete(id);
    } else {
      // Only a missing record makes it safe to continue an interrupted delete.
      await unlink(join(state.dir, `${id}.json`)).catch(ifMissing(undefined));
    }

    state.metas.delete(id);
    await removeChatFiles(state.dir, id);
  });
}

/** Run journals, background jobs, context stats, the working list, and kept results stored beside a chat. */
async function removeChatFiles(dir: string, id: string): Promise<void> {
  const paths = [join(dir, '.runs', id), join(dir, '.jobs', id), contextStatsPath(dir, id), join(dir, '.worklists', `${id}.json`), contextKeepsPath(dir, id),
    metaPath(dir, id), blobDir(dir, id)];

  forgetChatSelections(join(dir, id));
  await Promise.all(paths.map((path) => rm(path, { recursive: true, force: true }).catch(() => undefined)));
}

export async function removeOlder(
  state: WebSessionStoreState,
  id: string,
  cutoff: number,
): Promise<number | undefined> {
  return serial(state, id, async () => {
    const path = join(state.dir, `${id}.json`);
    const info = state.native ? undefined : await lstat(path).catch(ifMissing(undefined));

    if (!state.native && !info?.isFile()) return undefined;

    const record = await meta(state, id);
    if (!record || record.pinned || !(record.updatedAt < cutoff)) return undefined;

    const runs = await sessionRunBytes(state.dir, id);
    await closeBrowserSessions({ owner: join(state.dir, id) });

    const bytes = runs + (state.native ? await state.native.delete(id) : info!.size);
    if (!state.native) await unlink(path);
    state.metas.delete(id);
    await removeChatFiles(state.dir, id);

    return bytes;
  });
}
