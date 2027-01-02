import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import { DocsLink } from '@/shared/ui/docs-link';
import { ProjectShellView } from '@/features/projects/projects';
import { DocsPage } from './page';
import { DocsArticle } from './article';
import { docPages, findDocPage, documentHeadings } from './catalog';
import { parseDocBlocks } from './blocks';
import { readingMinutes } from './body';
import { diagramNames } from '@/docs/diagrams/registry';

it('offers documentation without leaving an active conversation', () => {
  const html = renderToStaticMarkup(<DocsLink />);

  expect(html).toContain('href="/docs/getting-started"');
  expect(html).toContain('target="_blank"');
  expect(html).toContain('Docs');
});

it('keeps article cross-links in the animated docs view', () => {
  const html = renderToStaticMarkup(<DocsArticle page={findDocPage('/docs/getting-started')!} />);
  const links = [...html.matchAll(/<a[^>]+href="\/docs\/[^"]+"[^>]*>/g)];

  expect(links.length).toBeGreaterThan(0);
  for (const link of links) expect(link[0]).not.toContain('target="_blank"');
});

it('keeps the docs entry visible before the first project is added', () => {
  const html = renderToStaticMarkup(<ProjectShellView
    catalog={{ defaultId: '', projects: [] }}
    project={undefined}
    api={fetch}
    ready={false}
    setCatalog={() => undefined}
    children={() => null}
    toolbar={<span />}
    notice={false}
    error=""
    setRetry={() => undefined}
    adding={false}
    setAdding={() => undefined}
    select={() => undefined}
  />);

  expect(html).toContain('Add a project to get started');
  expect(html).toContain('aria-label="Settings"');
  expect(html).toMatch(/<header[\s\S]*href="\/docs\/getting-started"[\s\S]*<\/header>/);
});

it('renders setup instructions and section navigation without a project or API', () => {
  const html = renderToStaticMarkup(<DocsPage path="/docs/models" />);

  expect(html).toContain('Documentation topics');
  expect(html).toContain('Setup');
  expect(html).toContain('Concepts');
  expect(html).toContain('Guides');
  expect(html).toContain('models.yml');
  expect(html).toContain('OPENAI_API_KEY');
  expect(html).toContain('aria-current="page"');
  expect(html).toContain('On this page');
});

it('provides direct URLs and useful recovery for unknown documentation topics', () => {
  expect(findDocPage('/docs')?.id).toBe('getting-started');
  expect(findDocPage('/docs/indexing/')?.id).toBe('indexing');
  expect(findDocPage('/docs/unknown')).toBeUndefined();

  const html = renderToStaticMarkup(<DocsPage path="/docs/unknown" />);
  expect(html).toContain('Page not found');
  expect(html).toContain('Getting started');
});

it('makes detailed workflows available as standalone guides', () => {
  for (const id of ['chats', 'browser-use', 'evaluations']) {
    const page = findDocPage(`/docs/${id}`);

    expect(page?.group).toBe('Guides');

    const html = renderToStaticMarkup(<DocsPage path={`/docs/${id}`} />);

    expect(html).toContain(`href="/docs/${id}" aria-current="page"`);
    expect(html).toContain('On this page');
    expect(html).not.toContain('Page not found');
  }
});

it('keeps published topics, cross-links, and section anchors consistent', () => {
  const ids = docPages.map((page) => page.id);
  expect(new Set(ids).size).toBe(ids.length);

  for (const page of docPages) {
    expect(page.content.length).toBeGreaterThan(500);

    const headings = documentHeadings(page.content);
    expect(new Set(headings.map((heading) => heading.id)).size).toBe(headings.length);

    for (const match of page.content.matchAll(/\]\(\/docs\/([a-z-]+)(?:#([a-z-]+))?\)/g)) {
      const target = docPages.find((candidate) => candidate.id === match[1]);
      expect(target, `${page.id} links to missing ${match[1]}`).toBeDefined();

      if (match[2]) expect(documentHeadings(target!.content).map((heading) => heading.id)).toContain(match[2]);
    }

    for (const match of page.content.matchAll(/\]\(#([a-z0-9-]+)\)/g)) {
      expect(headings.map((heading) => heading.id), `${page.id} links to missing #${match[1]}`).toContain(match[1]);
    }

    for (const line of page.content.split('\n').filter((text) => text.startsWith(':::'))) {
      expect(line, `${page.id} has a malformed container line`).toMatch(/^:::$|^::: (details|tabs|checklist|cards|flow|loop|diagram)\b/);
    }

    for (const block of parseDocBlocks(page.content)) {
      if (block.kind === 'markdown') expect(block.text, `${page.id} has an unclosed container`).not.toMatch(/^::: /m);
      if (block.kind === 'diagram') expect(diagramNames, `${page.id} uses unknown diagram`).toContain(block.name);
    }
  }
});

it('renders containers as disclosures, tabs, a checklist, and cards', () => {
  const content = [
    '::: details More limits', 'Hidden detail.', ':::',
    '::: tabs', '== OpenAI', 'Use openai.', '== Anthropic', 'Use anthropic.', ':::',
    '::: checklist', '- Install', '- Ask', ':::',
    '::: cards', '- [Chats](/docs/chats) — Keep work running.', ':::',
  ].join('\n');
  const html = renderToStaticMarkup(<DocsArticle page={{ ...docPages[0]!, content }} />);

  expect(html).toMatch(/<details[^>]*><summary>[\s\S]*More limits[\s\S]*Hidden detail\./);
  expect(html).toMatch(/role="tab"[^>]*aria-selected="true"[^>]*>OpenAI</);
  expect(html).toMatch(/role="tabpanel"[^>]*hidden=""[^>]*>[\s\S]*Use anthropic\./);
  expect(html).toContain('0 of 2 done');
  expect(html.match(/role="checkbox" aria-checked="false"/g)).toHaveLength(2);
  expect(html).toMatch(/<a href="\/docs\/chats" class="docs-card">[\s\S]*Keep work running\./);
});

it('excludes fenced examples from the page contents', () => {
  const headings = documentHeadings('## Real section\n```md\n## Example heading\n```\n## Next section');

  expect(headings.map((heading) => heading.id)).toEqual(['real-section', 'next-section']);
});

it('renders practical notes without changing local documentation link behavior', () => {
  const page = { ...docPages[0]!, content: '> **Restart required.** See [configuration](/docs/configuration).' };
  const html = renderToStaticMarkup(<DocsArticle page={page} />);

  expect(html).toContain('role="note"');
  expect(html).toContain('Restart required.');
  expect(html).toMatch(/<a href="\/docs\/configuration">/);
});

it('counts only text shown before details are expanded toward reading time', () => {
  const shown = Array.from({ length: 200 }, () => 'word').join(' ');
  const collapsed = `::: details Reference\n${shown}\n:::`;

  expect(readingMinutes(`${shown}\n\n${collapsed}`)).toBe(1);
  expect(readingMinutes(`${shown}\n\n${shown}`)).toBe(2);
});
