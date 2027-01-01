#!/usr/bin/env node
import { createServer, type Server } from 'node:http';
import { dirname, join } from 'node:path';
import { buildProjectHandler, defaultStaticRoot } from './runtime/project.js';
import { disposeProjectRuntime, installShutdown } from './runtime/shutdown.js';
import type { OwnedRuntime, ProjectRuntimeOptions } from './runtime/types.js';

import { writeModuleLog } from '../core/module-log.js';
import { codebergHome } from '../core/paths.js';
import { migrateProjectData, projectEnvironment, type ProjectCatalog } from '../core/projects.js';
import { defaultProviders } from '../providers/index.js';
import { ExtensionStore } from './extensions.js';
import { HOST, listenWeb, webProtocol } from './listener.js';
import { launcherControls } from './launcher-controls.js';
import { privateWriter } from './model-selection/writer.js';
import { publishCatalog } from './model-selection/publish.js';
import { ModelSettingsStore } from './model-selection/settings.js';
import { ProjectRequestRouter } from './projects.js';
import { setupNotice, startupTitle, webEntry } from './startup.js';
import { setupStatus } from './setup/status.js';
import { listenBrowserCancellation } from './tools/browser-cancellation.js';
import { PrivateToolSettings } from './tools/private-settings.js';
import { ToolSettingsStore } from './tools/settings.js';
import { requestProjectService } from './projects/request.js';
import { trackChatContext } from './sessions/context-stats.js';

// Serves the interactive chat UI over HTTP. The route streams the shared
// `toolLoopAgent()`'s UI-message output
// to a browser client that owns the conversation state. The library's
// seeded-question flow (`Agent.ask`) does not apply. Model setup is required for chat,
// while the shell and documentation remain available before setup.
//
// The web path now gets prompt caching, in-loop pruning (both ride on
// `toolLoopAgent()`), AND cross-turn history compaction — the browser holds the
// full conversation and re-sends it each turn, so the agent wraps the loop with
// `wrapToolLoopAgentWithCompaction` to keep it under the model's window.
//
// Still missing (by design): the conversation-lifetime evidence ledger from
// `Agent.ask`. It can't hang off the single shared agent without bleeding
// evidence across conversations — the UI switches between saved sessions, which
// are stateless on the server — so it stays an `Agent.ask`-only optimization.
//
// The port defaults to an uncommon high one (rather than the much-contended
// 3000) so it rarely collides with another dev server, while staying below the
// 49152+ ephemeral range so the OS won't have handed it to a transient client.
// It sits just past the daemon's 48080 so codeberg's two ports group together.
// Override with CODEBERG_WEB_PORT (the launcher sets it) or PORT.
const DEFAULT_PORT = 48088;

async function main(): Promise<void> {
  // Before anything starts a child process that would inherit them.
  launcherControls();

  process.env.CODEBERG_LOG_DIR ??= join(codebergHome(), 'logs');
  const entry = webEntry();

  const protocol = webProtocol(process.argv.slice(2));
  const providers = defaultProviders();
  const modelSettings = new ModelSettingsStore({
    writer: protocol.writer ? privateWriter(protocol.socket) : undefined,
    // Effort and the learning model are chosen in Models; these are only the starting values.
    defaultChat: { key: entry.modelSpec, effort: 'provider-default' },
    defaultLearning: { key: entry.modelSpec, effort: 'provider-default' },
    availableProvider: (provider) => Boolean(providers.get(provider)),
  });

  // Record each chat's context use for the composer's context panel.
  trackChatContext();

  const catalog = await loadProjectCatalog(entry.daemonUrl);
  const extensions = new ExtensionStore(codebergHome());
  const owned: OwnedRuntime[] = [];
  const { tools, callback } = await prepareTools(protocol);

  const server = createProjectServer({
    tools,
    catalog,
    entry,
    extensions,
    modelSettings,
    providers,
    owned,
    title: await startupTitle(modelSettings),
  }, protocol.projects);

  writeModuleLog('agent', 'started');

  if (callback) server.once('close', () => callback.close());
  startListener(server, modelSettings, protocol);
  installShutdown(server, owned);
}

async function prepareTools(protocol: ReturnType<typeof webProtocol>) {
  const failed = (error: unknown) => writeModuleLog('agent', 'web_search_start_failed', { error: String(error) });

  if (!('tools' in protocol)) {
    const tools = new ToolSettingsStore();
    void tools.restore().catch(failed);

    return { tools };
  }

  const home = codebergHome();
  const callback = await listenBrowserCancellation(join(dirname(protocol.socket), 'c.sock'), home);
  const tools = new PrivateToolSettings(protocol.socket, home);

  // Separate connections cannot rely on the local store's promise queue.
  await tools.restore().catch(failed);

  return { tools, callback };
}

function startListener(
  server: Server,
  modelSettings: ModelSettingsStore,
  protocol: ReturnType<typeof webProtocol>,
): void {
  const { socket, catalog } = protocol;
  const port = Number(process.env.CODEBERG_WEB_PORT ?? process.env.PORT ?? DEFAULT_PORT);

  server.once('listening', () => {
    const url = `http://${HOST}:${port}`;
    console.error(`codeberg-web listening on ${url}`);

    if (socket && catalog) {
      void publishCatalog(socket, modelSettings).catch(() => {
        writeModuleLog('agent', 'local_model_catalog_unavailable');
      });
    }

    void setupStatus(modelSettings).then((status) => {
      const notice = setupNotice(status, url);
      if (notice) process.stderr.write(notice);
    });
  });

  listenWeb(server, port, socket);
}

async function loadProjectCatalog(daemonUrl: string): Promise<ProjectCatalog> {
  const { response, body } = await requestProjectService(daemonUrl, '/projects');
  if (!response.ok) throw new Error('Restart codeberg-d after upgrading to enable projects.');

  const catalog = body as ProjectCatalog;
  await migrateProjectData(codebergHome(), catalog);

  return catalog;
}

function createProjectServer(options: ProjectRuntimeOptions, localProjects: boolean): Server {
  const { catalog, entry, extensions } = options;

  const router = new ProjectRequestRouter({
    catalog,
    localProjects,
    title: options.title,
    staticRoot: process.env.CODEBERG_WEB_ROOT ?? defaultStaticRoot(),
    daemonUrl: entry.daemonUrl,
    extensions: (req, res, project) =>
      extensions.route(req, res, projectEnvironment(process.env, project, catalog)),
    tools: options.tools,
    setup: () => setupStatus(options.modelSettings),
    dispose: (id) => disposeProjectRuntime(options.owned, id),
    build: (project) => buildProjectHandler(project, options),
  });
  const server = createServer((req, res) => router.handle(req, res));
  server.once('listening', () => {
    void router.restoreSchedules().catch((error) => console.error('Schedule recovery failed:', error));
  });

  return server;
}

main().catch((err: unknown) => {
  writeModuleLog('agent', 'startup_failed', { error: String(err) });
  console.error(err);
  process.exit(1);
});
