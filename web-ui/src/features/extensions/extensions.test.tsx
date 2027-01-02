import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import { ProjectExtensions, SkillsView } from './extensions';
import { McpServersView } from './mcp-servers';
import { ProjectApiContext } from '@/features/projects/project-api';

const project = { id: 'p-0123456789abcdef', name: 'Example', roots: [{ key: 'example', root: '/example' }] };

function render(kind: 'mcp' | 'skill') {
  const api = { project, fetch, ready: true };

  return renderToStaticMarkup(
    <ProjectApiContext.Provider value={api}>
      <ProjectExtensions kind={kind} />
    </ProjectApiContext.Provider>,
  );
}

type McpState = Parameters<typeof McpServersView>[0];

function renderMcp(servers: McpState['servers'], mcpEnabled = true) {
  const state: McpState = {
    project,
    servers,
    mcpEnabled,
    warnings: [],
    loading: false,
    catalogError: '',
    retry: () => {},
    pending: [],
    error: '',
    toggle: async () => {},
  };

  return renderToStaticMarkup(<McpServersView {...state} />);
}

type SkillState = Parameters<typeof SkillsView>[0];

function renderSkills(skills: SkillState['skills']) {
  const state: SkillState = {
    project,
    api: fetch,
    skills,
    scope: 'project',
    setScope: () => {},
    importing: false,
    setImporting: () => {},
    loading: false,
    catalogError: '',
    retry: () => {},
    pending: [],
    error: '',
    toggle: async () => {},
  };

  return renderToStaticMarkup(<SkillsView {...state} />);
}

it('links MCP and skill authoring to the docs and renders the import section only for skills', () => {
  const mcp = render('mcp');
  const skill = render('skill');

  expect(mcp).toContain('href="/docs/mcps#add-a-server"');
  expect(mcp).not.toContain('<form');
  expect(mcp).not.toContain('aria-label="Import skill files"');

  // The import section holds the drop zone's file input; no authoring textarea remains.
  expect(skill).toContain('href="/docs/skills#write-a-skill"');
  expect(skill).toMatch(/<section aria-label="Import skill files"[\s\S]*type="file"/);
  expect(skill).not.toContain('<textarea');
  expect(skill).not.toContain('/docs/mcps');
});

it('summarizes each skill as its scope and description, falling back to an empty list', () => {
  const html = renderSkills([
    { name: 'review', description: 'Review changes', scope: 'global', enabled: true },
    { name: 'explain', description: 'Explain code', scope: 'custom', enabled: false },
  ]);

  // A known scope is named and joined to the description; an unknown scope shows as is.
  expect(html).toMatch(/>[^<]+ · Review changes</);
  expect(html).toContain('>custom · Explain code<');

  const empty = renderSkills([]);
  expect(empty).not.toContain('role="switch"');
  expect(empty).toContain('border-dashed');
});

it('shows each configured MCP server as a switch that reflects whether the project turned it off', () => {
  const html = renderMcp([
    { name: 'tracker', kind: 'http', scope: 'global', enabled: true },
    { name: 'files', kind: 'stdio', scope: 'project', enabled: false },
    { name: 'custom', kind: 'websocket' },
  ]);

  expect(html.match(/role="switch"/g)).toHaveLength(3);
  expect(html.match(/checked=""/g)).toHaveLength(2);
  expect(html).toMatch(/aria-label="tracker"[^>]*checked=""/);

  // A known transport and scope join with a separator; an unknown kind shows as is.
  expect(html).toMatch(/>[^<]+ · [^<]+</);
  expect(html).toContain('>websocket<');
});

it('lists no switches when nothing is configured or MCP is turned off', () => {
  expect(renderMcp([])).not.toContain('role="switch"');

  const off = renderMcp([{ name: 'tracker', kind: 'http', enabled: true }], false);
  expect(off).not.toContain('role="switch"');
  expect(off).toContain('CODEBERG_MCP_USE=false');
});
