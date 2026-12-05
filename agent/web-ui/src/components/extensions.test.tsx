import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import { ProjectExtensions } from './extensions';
import { McpServersView } from './mcp-servers';
import { ProjectApiContext } from '@/lib/project-api';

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

it('points MCP setup to the docs and keeps the skill editor for skills', () => {
  const mcp = render('mcp');
  const skill = render('skill');
  expect(mcp).toContain('href="/docs/mcps#add-a-server"');
  expect(mcp).not.toContain('<form');
  expect(skill).toContain('Instructions');
  expect(skill).toContain('Choose skill files');
  expect(skill).toContain('Drop skill files here');
  expect(skill).not.toContain('/docs/mcps');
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
