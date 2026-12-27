import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it, vi } from 'vitest';
import { projectDataHome } from '../../core/projects.js';
import { restoreScheduledProjects } from './scheduled.js';
import { ProjectRequestRouterState } from './state.js';

it('bounds outstanding queue probes and recovers later projects after a failed probe', async () => {
  const home = await mkdtemp(join(tmpdir(), 'codeberg-probes-'));
  let visited = 0;
  const projects = Array.from({ length: 100 }, (_, i) => ({
    get id() {
      visited++;

      return 'p-' + i.toString(16).padStart(16, '0');
    },
    name: String(i),
    roots: [],
  }));
  const build = vi.fn(async () => () => undefined);
  const state = new ProjectRequestRouterState({
    home,
    daemonUrl: 'http://unused',
    build,
    catalog: { version: 1, defaultId: '', legacyId: '', projects },
  });

  try {
    const last = projects.at(-1)!;
    await mkdir(join(projectDataHome(home, last.id), 'web-sessions', '.jobs'), { recursive: true });
    await writeFile(projectDataHome(home, projects[0]!.id), 'not a directory');

    visited = 0;
    const recovery = restoreScheduledProjects(state);
    const pending = visited;

    await expect(recovery).rejects.toMatchObject({ code: 'ENOTDIR' });
    expect(pending).toBeLessThan(projects.length);
    expect(build).toHaveBeenCalledExactlyOnceWith(last);
  } finally {
    await rm(home, { recursive: true, force: true });
  }
});

it('does not revive removed or deleting projects while their queue probes finish', async () => {
  const home = await mkdtemp(join(tmpdir(), 'codeberg-probes-'));
  const removed = { id: 'p-0000000000000001', name: 'removed', roots: [] };
  const deleting = { id: 'p-0000000000000002', name: 'deleting', roots: [] };
  const build = vi.fn(async () => () => undefined);
  const state = new ProjectRequestRouterState({
    home,
    daemonUrl: 'http://unused',
    build,
    catalog: { version: 1, defaultId: '', legacyId: '', projects: [removed, deleting] },
  });

  try {
    for (const project of state.catalog.projects) {
      await mkdir(join(projectDataHome(home, project.id), 'web-sessions', '.jobs'), { recursive: true });
    }

    const recovery = restoreScheduledProjects(state);
    state.catalog = { ...state.catalog, projects: [deleting] };
    state.deleting.add(deleting.id);
    await recovery;

    expect(build).not.toHaveBeenCalled();
  } finally {
    await rm(home, { recursive: true, force: true });
  }
});
