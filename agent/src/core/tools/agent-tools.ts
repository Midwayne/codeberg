import { browserToolSource } from '../browser/tools.js';
import { searchBundleSource } from './search-bundle.js';
import type { ToolSet } from 'ai';
import type { CanvasStore } from '../canvas/store.js';
import { canvasToolSource } from '../canvas/tools.js';

import { DaemonClient } from '../client.js';
import { ContextStore } from '../context/store.js';
import { contextToolSource } from '../context/tools.js';
import { extractEvidence } from '../evidence-extract.js';
import type { LearningSettings } from '../learning/preferences.js';
import type { LearningStore } from '../learning/store.js';
import { learningToolSource } from '../learning/tools.js';
import type { McpToolSource } from '../mcp/tools.js';
import type { SearchResult } from '../types.js';
import type { WebConfig } from '../web/types.js';
import { collectTools, daemonToolSource, searchCodeSource, webToolSource } from './index.js';
import type { ModelInput } from '../model-types.js';
import type { BrowserUsageSink } from '../browser/protocol.js';
import { scheduleToolSource } from '../schedules/tools.js';
import { worklistToolSource } from '../worklist/tools.js';
import { contextControlToolSource } from '../request-budget/tools.js';

interface AgentToolOptions {
  env?: NodeJS.ProcessEnv;
  browserModel?: string;
  browserOwner?: string;
  browserInputs?: readonly ModelInput[];
  onBrowserUsage?: BrowserUsageSink;
  daemon: DaemonClient;
  canvas?: CanvasStore;
  context: ContextStore;
  learning?: LearningStore;
  learningSettings?: () => LearningSettings;
  web: WebConfig;
  mcp: () => McpToolSource;
  defaultSearchK: number;
  searchBundle?: boolean;
  onResults: (hits: SearchResult[]) => void;
}

/** Owns tool ordering and evidence extraction for every agent turn. */
export async function createAgentTools(opts: AgentToolOptions): Promise<ToolSet> {
  const specs = await opts.daemon.listTools();
  const vectors = specs.some((spec) => spec.name === 'search');

  // search_code stays first so it cannot be shadowed by another source.
  return collectTools([
    ...(vectors ? [searchCodeSource({
      daemon: opts.daemon,
      defaultK: opts.defaultSearchK,
      onResults: opts.onResults,
    })] : []),
    ...(vectors && opts.searchBundle ? [searchBundleSource(opts)] : []),
    scheduleToolSource(),
    worklistToolSource(),
    contextControlToolSource(),
    ...(opts.learning ? [learningToolSource(opts.learning, opts.learningSettings)] : []),
    contextToolSource(opts.context),
    ...(opts.canvas ? [canvasToolSource(opts.canvas)] : []),
    browserToolSource({ ...opts.env, CODEBERG_WEB_USE: String(opts.web.enabled) }, opts.browserModel, undefined, opts.browserOwner, opts.browserInputs, opts.onBrowserUsage),
    daemonToolSource({
      daemon: opts.daemon,
      specs,
      onToolResult: (name, output) => {
        const hits = extractEvidence(name, output);
        if (hits.length > 0) {
          opts.onResults(hits);
        }
      },
    }),
    webToolSource(opts.web),
    opts.mcp(),
  ]);
}
