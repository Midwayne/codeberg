import { access } from 'node:fs/promises';
import { join } from 'node:path';
import { ifMissing } from '../../core/fs.js';
import { projectDataHome } from '../../core/projects.js';
import { projectHandler } from './routing.js';
import type { ProjectRequestRouterState } from './state.js';

// Leave room for the first page's file reads instead of queueing the entire catalog.
const PROBE_WORKERS = 16;

/** Wake persisted project queues on startup even if no browser opens the project. */
export async function restoreScheduledProjects(state: ProjectRequestRouterState): Promise<void> {
  const { projects } = state.catalog;
  const pending = projects.values();
  const starts: Promise<unknown>[] = [];
  let failure: unknown;

  async function worker() {
    for (const project of pending) {
      try {
        if (!await hasQueue(state.home, project.id)) continue;

        // A deletion can finish while this project waits to be probed.
        if (state.deleting.has(project.id)) continue;

        if (projects !== state.catalog.projects && !state.catalog.projects.some(({ id }) => id === project.id)) continue;

        // A slow runtime must not block probes for other projects.
        starts.push(projectHandler(state, project).catch((error) => {
          console.error(`Scheduled project ${project.id} could not start:`, error);
        }));
      } catch (error) {
        // An unreadable directory must not strand later projects.
        failure ??= error;
      }
    }
  }

  await Promise.all(Array.from({ length: Math.min(projects.length, PROBE_WORKERS) }, worker));
  await Promise.all(starts);
  if (failure) throw failure;
}

async function hasQueue(home: string, id: string): Promise<boolean> {
  const directory = join(projectDataHome(home, id), 'web-sessions');
  const found = await Promise.allSettled(['.schedules/queue.json', '.jobs'].map((name) =>
    access(join(directory, name)).then(() => true, ifMissing(false)),
  ));

  for (const result of found) {
    if (result.status === 'rejected') throw result.reason;
  }

  return found.some((result) => result.status === 'fulfilled' && result.value);
}
