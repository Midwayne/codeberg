import { resolve } from 'node:path';
import { codebergHome } from '../../core/paths.js';
import type { Project, ProjectCatalog } from '../../core/projects.js';
import { projectDataHome } from '../../core/projects.js';
import type { ProjectRouterOptions } from '../projects.js';
import { ToolSettingsStore, type ToolSettingsAccess } from '../tools/settings.js';
import { CatalogGeneration } from './generation.js';
import { UpdateControl } from '../update/control.js';

export class ProjectRequestRouterState {
  catalog: ProjectCatalog;

  readonly generation?: CatalogGeneration;

  readonly home: string;

  readonly tools: ToolSettingsAccess;

  readonly updates: UpdateControl;

  readonly handlers = new Map<string, ReturnType<ProjectRouterOptions['build']>>();

  readonly deleting = new Set<string>();

  readonly active = new Map<string, number>();

  constructor(readonly options: ProjectRouterOptions) {
    this.catalog = options.catalog;
    if (options.localProjects) this.generation = new CatalogGeneration(options.catalog);

    this.home = resolve(options.home ?? codebergHome());
    this.tools = options.tools ?? new ToolSettingsStore({ home: this.home });
    this.updates = options.updates ?? new UpdateControl();
  }

  projectInfo = (project: Project) => ({
    ...project,
    configDirectory: projectDataHome(this.home, project.id),
  });
}
