import { AlertTriangle } from 'lucide-react';

import { EmptyList, GuideLink, SCOPES, ToggleList } from './extension-list';
import { LoadingBoundary } from '@/shared/ui/loading';
import { ErrorNotice } from '@/shared/ui/ui';
import type { Project } from '@/features/projects/project-api';
import type { McpEntry } from './extension-catalog';
import { useMcpServers } from './use-mcp-servers';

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
      <EmptyList status>
        MCP servers are turned off. Remove <code className="font-mono text-xs">CODEBERG_MCP_USE=false</code> from
        your Codeberg config to use them.
      </EmptyList>
    );

  if (!state.servers?.length) return <EmptyList>No MCP servers configured yet.</EmptyList>;

  return (
    <ToggleList
      label="Configured MCP servers"
      rows={state.servers.map((server) => ({ ...server, summary: serverSummary(server) }))}
      pending={state.pending}
      onToggle={(name, enabled) => void state.toggle(name, enabled)}
    />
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
    <GuideLink href={ADD_GUIDE} label="How to add an MCP server">
      Add servers in an <code className="font-mono text-xs">mcp.json</code> file. Changes apply on the next chat turn.
    </GuideLink>
  );
}

const TRANSPORTS: Record<string, string> = { stdio: 'Local process', http: 'HTTP', sse: 'SSE' };

function serverSummary(server: McpEntry): string {
  const transport = TRANSPORTS[server.kind] ?? server.kind;
  const scope = server.scope ? SCOPES[server.scope] ?? server.scope : '';

  return [transport, scope].filter(Boolean).join(' · ');
}
