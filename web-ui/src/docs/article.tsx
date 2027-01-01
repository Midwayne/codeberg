import { ArrowLeft, ArrowRight, ChevronRight } from 'lucide-react';
import { docPages, documentHeadings, type DocPage } from './catalog';
import type { TopicMotion } from './routing';
import { DocsBody, readingMinutes } from './body';
import { useActiveHeading } from './use-active-heading';

export function DocsArticle({ page, motion = 'instant' }: { page: DocPage; motion?: TopicMotion }) {
  return (
    <article className={`min-w-0 ${motion === 'instant' ? '' : 'docs-topic-enter'}`} data-direction={motion}>
      <h1 id="doc-title" tabIndex={-1} className="docs-title">
        <span aria-hidden="true" className="docs-title-parent">{page.group}</span>
        <ChevronRight aria-hidden="true" className="docs-title-chevron" />
        {page.title}
      </h1>
      <p className="docs-lead">{page.summary}</p>
      <p className="docs-reading-time">{readingMinutes(page.content)} min read</p>
      <DocsBody page={page.id} content={page.content} />
      <DocsPagination page={page} />
    </article>
  );
}

export function DocsContents({ page }: { page: DocPage }) {
  const headings = documentHeadings(page.content);
  const active = useActiveHeading(headings.map((heading) => heading.id));

  return (
    <nav aria-label="On this page" className="docs-contents sticky top-24 space-y-3 text-xs">
      <h2 className="docs-nav-caption">On this page</h2>
      <ul>
        {headings.map(({ id, title }) => (
          <li key={id}>
            <a href={`#${id}`} aria-current={id === active ? 'location' : undefined}>{title}</a>
          </li>
        ))}
      </ul>
    </nav>
  );
}

function DocsPagination({ page }: { page: DocPage }) {
  const index = docPages.indexOf(page);
  const previous = docPages[index - 1];
  const next = docPages[index + 1];

  return (
    <nav aria-label="Adjacent documentation topics" className="docs-pagination">
      {previous && <PageLink page={previous} label="Previous" direction="previous" />}
      {next && <PageLink page={next} label="Next" direction="next" />}
    </nav>
  );
}

function PageLink({ page, label, direction }: { page: DocPage; label: string; direction: 'previous' | 'next' }) {
  const Arrow = direction === 'next' ? ArrowRight : ArrowLeft;

  return (
    <a href={`/docs/${page.id}`} className={`docs-${direction}`}>
      <span className="text-xs text-muted-foreground">{label}</span>
      <span className="inline-flex items-center gap-2 text-foreground">
        {direction === 'previous' && <Arrow aria-hidden="true" className="size-4" />}
        {page.title}
        {direction === 'next' && <Arrow aria-hidden="true" className="size-4" />}
      </span>
    </a>
  );
}
