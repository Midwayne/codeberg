import { access } from 'node:fs';
import { join } from 'node:path';
import { projectDataHome } from '../../core/projects.js';
import { projectHandler } from './routing.js';
import type { ProjectRequestRouterState } from './state.js';

// Leave room for the first page's file reads instead of queueing the entire catalog.
const PROBE_WORKERS = 64;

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
    queueExists(join(directory, name)),
  ));

  for (const result of found) {
    if (result.status === 'rejected') throw result.reason;
  }

  return found.some((result) => result.status === 'fulfilled' && result.value);
}

// Missing queues are common. Handle ENOENT in the callback to avoid creating
// rejected promises and capturing async stacks for every inactive project.
function queueExists(path: string): Promise<boolean> {
  return new Promise((resolve, reject) => {
    access(path, (error) => {
      if (error && error.code !== 'ENOENT') reject(error);
      else resolve(!error);
    });
  });
}
