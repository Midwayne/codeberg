import { Children, type ReactNode } from 'react';
import { Link } from 'lucide-react';
import { Streamdown } from 'streamdown';
import { headingId } from './catalog';
import { DocsNote } from './note';

function sectionHeading({ children }: { children?: ReactNode }) {
  const title = Children.toArray(children).join('');
  const id = headingId(title);

  return (
    <h2 id={id} tabIndex={-1} className="docs-heading scroll-mt-24">
      {children}
      <a href={`#${id}`} aria-label={`Link to ${title}`} className="docs-heading-link"><Link aria-hidden="true" className="size-4" /></a>
    </h2>
  );
}

function docsLink({ href, children }: { href?: string; children?: ReactNode }) {
  const local = href === '/docs' || href?.startsWith('/docs/') || href?.startsWith('#');

  return <a href={href} target={local ? undefined : '_blank'} rel={local ? undefined : 'noopener noreferrer'}>{children}</a>;
}

const components = { h2: sectionHeading, a: docsLink, blockquote: DocsNote };

/** Render one Markdown fragment with the docs heading, link, and note conventions. */
export function DocsMarkdown({ children }: { children: string }) {
  return (
    <Streamdown mode="static" components={components} controls={{ table: false }} linkSafety={{ enabled: false }}>
      {children}
    </Streamdown>
  );
}
