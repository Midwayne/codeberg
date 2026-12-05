import { EmptyList, GuideLink, SCOPES, ToggleList } from './extension-list';
import { LoadingBoundary } from './loading';
import { McpServers } from './mcp-servers';
import { SkillImport } from './skill-import';
import { ErrorNotice, Select } from './ui';
import type { SkillEntry } from '../lib/extension-catalog';
import { useProjectApi, type Project } from '../lib/project-api';
import { useExtensions } from '../lib/use-extensions';

const WRITE_GUIDE = '/docs/skills#write-a-skill';

type ProjectExtensionsProps = { kind: 'mcp' | 'skill' };

export function ProjectExtensions({ kind }: ProjectExtensionsProps) {
  const { project, fetch: api } = useProjectApi();

  if (!project)
    return (
      <p role="status" className="text-sm text-muted-foreground">
        Select a project to manage its MCPs and skills.
      </p>
    );

  return kind === 'mcp' ? (
    <McpServers key={project.id} project={project} api={api} />
  ) : (
    <Skills key={project.id} project={project} api={api} />
  );
}

type SkillsProps = { project: Project; api: typeof fetch };

function Skills(props: SkillsProps) {
  return <SkillsView {...useExtensions(props)} />;
}

type SkillsViewProps = ReturnType<typeof useExtensions>;

export function SkillsView(state: SkillsViewProps) {
  return (
    <section aria-label="Skills" className="space-y-6">
      <div className="space-y-2">
        <h2 className="settings-panel-heading text-lg font-semibold">Skills</h2>
        <p className="max-w-prose text-sm leading-6 text-muted-foreground">
          Reusable instructions the agent follows when a task matches. Turn a skill off to hide it
          in {state.project.name}; its files stay in place.
        </p>
      </div>

      {state.catalogError && (
        <ErrorNotice title="Could not load skills" detail={state.catalogError} onRetry={state.retry} />
      )}

      <LoadingBoundary loading={state.loading} label="Loading skills…" kind="list">
        {state.skills && <SkillList state={state} />}
      </LoadingBoundary>

      {state.error && (
        <p role="alert" className="break-words text-sm text-destructive">
          {state.error}
        </p>
      )}

      <SkillImportSection state={state} />

      <GuideLink href={WRITE_GUIDE} label="How to write a skill">
        Skills are Markdown files with a name and a description. Changes apply on the next chat turn.
      </GuideLink>
    </section>
  );
}

function SkillList({ state }: { state: SkillsViewProps }) {
  if (!state.skills?.length) return <EmptyList>No skills yet. Import one below.</EmptyList>;

  return (
    <ToggleList
      label="Configured skills"
      rows={state.skills.map((skill) => ({ ...skill, summary: skillSummary(skill) }))}
      pending={state.pending}
      onToggle={(name, enabled) => void state.toggle(name, enabled)}
    />
  );
}

function SkillImportSection({ state }: { state: SkillsViewProps }) {
  const scopeLabel = state.scope === 'global' ? 'All projects' : state.project.name;

  return (
    <div className="space-y-4 border-t border-border pt-5">
      <label className="block space-y-2 text-sm">
        <span className="block">Import into</span>
        <Select disabled={state.importing} value={state.scope} onChange={(event) => state.setScope(event.target.value)}>
          <option value="project">{state.project.name}</option>
          <option value="global">All projects</option>
        </Select>
      </label>

      <SkillImport
        api={state.api}
        scope={state.scope}
        scopeLabel={scopeLabel}
        onImported={state.retry}
        onBusyChange={state.setImporting}
      />
    </div>
  );
}

function skillSummary(skill: SkillEntry): string {
  return [SCOPES[skill.scope] ?? skill.scope, skill.description].filter(Boolean).join(' · ');
}
