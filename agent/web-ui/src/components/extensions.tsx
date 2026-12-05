import { LoadingBoundary } from './loading';
import { ExtensionForm } from './extension-form';
import { McpServers } from './mcp-servers';
import { useExtensions } from '../lib/use-extensions';

import { ErrorNotice, Select } from './ui';
import { SkillImport } from './skill-import';
import { useProjectApi, type Project } from '../lib/project-api';

type ProjectExtensionsProps = { kind: 'mcp' | 'skill' };

export function ProjectExtensions({ kind }: ProjectExtensionsProps) {
  const { project, fetch: api } = useProjectApi();
  if (project && kind === 'mcp') return <McpServers key={project.id} project={project} api={api} />;

  return project ? (
    <Extensions key={project.id} project={project} api={api} />
  ) : (
    <p role="status" className="text-sm text-muted-foreground">
      Select a project to manage its MCPs and skills.
    </p>
  );
}
type ExtensionsProps = { project: Project; api: typeof fetch };

function Extensions(props: ExtensionsProps) {
  const state = useExtensions(props);

  return <ExtensionsView {...state} />;
}

type ExtensionsViewProps = ReturnType<typeof useExtensions>;

export function ExtensionsView(state: ExtensionsViewProps) {
  return (
    <section aria-label={state.title} className="space-y-6">
      <div>
        <h2 className="settings-panel-heading text-lg font-semibold">{state.title}</h2>
        <p className="mt-1 text-sm text-muted-foreground">
          {state.project.name} inherits global skills. Project skills take precedence.
        </p>
      </div>
      {state.catalogError && (
        <ErrorNotice
          title={`Could not load ${state.title}`}
          detail={state.catalogError}
          onRetry={() => state.setRevision((value) => value + 1)}
        />
      )}
      <ExtensionCatalogView state={state} />
      <label className="block space-y-2 text-sm">
        <span className="block">Available in</span>
        <Select
          disabled={state.busy || state.importing}
          value={state.scope}
          onChange={(event) => state.setScope(event.target.value)}
        >
          <option value="project">{state.project.name}</option>
          <option value="global">All projects</option>
        </Select>
      </label>
      <SkillImport
        api={state.api}
        scope={state.scope}
        scopeLabel={state.scope === 'global' ? 'All projects' : state.project.name}
        onImported={() => state.setRevision((value) => value + 1)}
        onBusyChange={state.setImporting}
      />
      <ExtensionForm state={state} />
    </section>
  );
}

type ExtensionCatalogViewProps = { state: Parameters<typeof ExtensionsView>[0] };

function ExtensionCatalogView({ state }: ExtensionCatalogViewProps) {
  return (
    <section aria-label={`Available ${state.title}`}>
      <h3 className="mb-2 text-sm font-medium">Available skills</h3>
      <LoadingBoundary
        loading={!state.catalog && !state.catalogError}
        label={`Loading ${state.title.toLowerCase()}…`}
        kind="list"
      >
        {state.catalogError && !state.catalog ? (
          <p className="text-xs text-muted-foreground">Catalog unavailable.</p>
        ) : !state.entries?.length ? (
          <p className="text-xs text-muted-foreground">None available yet.</p>
        ) : (
          <ul className="divide-y divide-border">
            {state.entries.map((item) => (
              <li key={item.name} className="flex items-start justify-between gap-3 py-3 text-sm">
                <div className="min-w-0">
                  <p className="break-words">{item.name}</p>
                </div>
                <span className="shrink-0 text-xs text-muted-foreground">
                  {item.scope}
                </span>
              </li>
            ))}
          </ul>
        )}
      </LoadingBoundary>
    </section>
  );
}
