import { BookOpen, AlertTriangle } from 'lucide-react';

import { Toggle } from './learning-controls';
import { LoadingBoundary } from './loading';
import { ErrorNotice } from './ui';
import type { Project } from '../lib/project-api';
import type { McpEntry } from '../lib/use-extensions';
import { useMcpServers } from '../lib/use-mcp-servers';

const ADD_GUIDE = '/docs/mcps#add-a-server';

type McpServersProps = { project: Project; api: typeof fetch };

export function McpServers({ project, api }: McpServersProps) {
  return <McpServersView project={project} {...useMcpServers(api)} />;
}

type McpServersViewProps = { project: Project } & ReturnType<typeof useMcpServers>;

export function McpServersView(state: McpServersViewProps) {
  return (
    <section aria-label="MCP servers" className="space-y-6">
      <div className="space-y-2">
        <h2 className="settings-panel-heading text-lg font-semibold">MCP servers</h2>
        <p className="max-w-prose text-sm leading-6 text-muted-foreground">
          Connect issue trackers, databases, and other services. Turn a server off to hide its tools
          in {state.project.name}; its configuration stays in place.
        </p>
      </div>

      {state.catalogError && (
        <ErrorNotice title="Could not load MCP servers" detail={state.catalogError} onRetry={state.retry} />
      )}

      <LoadingBoundary loading={state.loading} label="Loading MCP servers…" kind="list">
        {state.servers && <McpServerList state={state} />}
      </LoadingBoundary>

      {state.error && (
        <p role="alert" className="break-words text-sm text-destructive">
          {state.error}
        </p>
      )}

      <McpWarnings warnings={state.warnings} />
      <AddServerGuide />
    </section>
  );
}

function McpServerList({ state }: { state: McpServersViewProps }) {
  if (!state.mcpEnabled)
    return (
      <p role="status" className="rounded-lg border border-dashed border-border px-4 py-6 text-center text-sm text-muted-foreground">
        MCP servers are turned off. Remove <code className="font-mono text-xs">CODEBERG_MCP_USE=false</code> from
        your Codeberg config to use them.
      </p>
    );

  if (!state.servers?.length)
    return (
      <p className="rounded-lg border border-dashed border-border px-4 py-6 text-center text-sm text-muted-foreground">
        No MCP servers configured yet.
      </p>
    );

  return (
    <ul aria-label="Configured MCP servers" className="divide-y divide-border rounded-lg border border-border px-4">
      {state.servers.map((server) => (
        <li key={server.name}>
          <Toggle
            small
            label={server.name}
            description={serverSummary(server)}
            checked={server.enabled !== false}
            disabled={state.pending.includes(server.name)}
            onChange={(enabled) => void state.toggle(server.name, enabled)}
          />
        </li>
      ))}
    </ul>
  );
}

function McpWarnings({ warnings }: { warnings: string[] }) {
  if (!warnings.length) return null;

  return (
    <div role="status" className="space-y-2 rounded-lg border border-border bg-muted/40 p-3">
      <p className="flex items-center gap-2 text-xs font-medium">
        <AlertTriangle aria-hidden="true" className="size-3.5" />
        Configuration warnings
      </p>
      <ul className="space-y-1">
        {warnings.map((warning) => (
          <li key={warning} className="break-words text-xs leading-5 text-muted-foreground">
            {warning}
          </li>
        ))}
      </ul>
    </div>
  );
}

function AddServerGuide() {
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border pt-5 text-sm">
      <p className="max-w-prose text-muted-foreground">
        Add servers in an <code className="font-mono text-xs">mcp.json</code> file. Changes apply on the next chat turn.
      </p>
      <a
        href={ADD_GUIDE}
        className="inline-flex min-h-11 items-center gap-2 rounded-lg border border-border px-3 hover:bg-accent md:min-h-9"
      >
        <BookOpen aria-hidden="true" className="size-4" />
        How to add an MCP server
      </a>
    </div>
  );
}

const TRANSPORTS: Record<string, string> = { stdio: 'Local process', http: 'HTTP', sse: 'SSE' };

const SCOPES: Record<string, string> = { project: 'This project', global: 'All projects', repository: 'Repository file' };

function serverSummary(server: McpEntry): string {
  const transport = TRANSPORTS[server.kind] ?? server.kind;
  const scope = server.scope ? SCOPES[server.scope] ?? server.scope : '';

  return [transport, scope].filter(Boolean).join(' · ');
}
