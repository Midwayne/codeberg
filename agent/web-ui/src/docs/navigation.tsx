import { docGroups, docPages, type DocPage } from './catalog';

type DocsNavigationProps = {
  current?: DocPage;
};

export function DocsNavigation({ current }: DocsNavigationProps) {
  return (
    <nav aria-label="Documentation topics" className="docs-nav">
      {docGroups.map((group) => <DocsGroup key={group} group={group} pages={docPages} current={current} />)}
    </nav>
  );
}

function DocsGroup({ group, pages, current }: { group: string; pages: DocPage[]; current?: DocPage }) {
  const topics = pages.filter((page) => page.group === group);
  if (!topics.length) return null;

  return (
    <section aria-label={group}>
      <h2 className="docs-nav-caption">{group}</h2>
      <ul>
        {topics.map((page) => (
          <li key={page.id}>
            <a
              href={`/docs/${page.id}`}
              aria-current={page.id === current?.id ? 'page' : undefined}
              className="docs-nav-link"
            >
              {page.title}
            </a>
          </li>
        ))}
      </ul>
    </section>
  );
}
