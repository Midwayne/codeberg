import type { IncomingMessage } from 'node:http';

import type { ProjectCatalog } from '../../core/projects.js';
import { HttpError } from '../../core/http-error.js';
import { daemon } from './request.js';
import type { ProjectRequestRouterState } from './state.js';

/** Rust supplies the generation on the private socket. Never use a browser
 * header as an authority for the project or its directories. */
export class CatalogGeneration {
  private applied = 0n;
  private pending?: Promise<void>;

  constructor(private snapshot: ProjectCatalog) {}

  async synchronize(state: ProjectRequestRouterState, request: IncomingMessage): Promise<void> {
    const header = request.headers['x-codeberg-catalog-generation'];
    if (typeof header !== 'string' || !/^\d{1,20}$/.test(header)) {
      throw new HttpError(503, 'Missing project registry version. Restart Codeberg with matching components.');
    }

    const generation = BigInt(header);
    let refreshes = 0;

    // A write handler can replace the cached catalog while a read is in
    // flight. Reconcile that replacement before using either selection.
    while (generation > this.applied || this.snapshot !== state.catalog) {
      if (refreshes >= 2) {
        throw new HttpError(503, 'Projects changed during selection. Refresh projects and try again.');
      }

      refreshes++;
      this.pending ??= this.refresh(state, generation).finally(() => {
        this.pending = undefined;
      });

      await this.pending;
    }
  }

  private async refresh(state: ProjectRequestRouterState, generation: bigint) {
    const before = state.catalog;
    const fresh: ProjectCatalog = await daemon(state, '/projects');

    if (before !== state.catalog) return;

    this.snapshot = fresh;
    state.catalog = fresh;

    if (generation > this.applied) this.applied = generation;
  }
}
