import { lazy, Suspense, useId, useMemo, useRef, useState, type ReactNode } from 'react';
import { Streamdown, type CustomRendererProps } from 'streamdown';

import { CitationTooltip } from '@/features/chat/sources/citation-tooltip';
import { renderLinkConfirmation } from './link-confirmation';
import { useSourceSelection } from '@/features/chat/sources/source-selection';
import { CITE_TAG, parseCiteSource, type Citation } from '@/features/chat/sources/citations';
import { transformCitations } from '@/features/chat/sources/citations';
import { useCopied } from '@/shared/hooks/use-copied';

/**
 * The markdown engine behind <Response>, plus citation rendering. This module
 * statically imports streamdown (shiki + mermaid — the bulk of the bundle), so
 * it must only ever be loaded via response.tsx's lazy() to keep the app shell
 * small.
 *
 * Agent citations (`[path:12-40]`) are rewritten to numbered `<cite-chip>`
 * tags before rendering (see lib/citations.ts) and drawn as small chips that
 * show the full source on hover. In a chat, clicking one opens the cited file
 * beside the transcript; elsewhere (docs, dialogs) it copies the source. The
 * paths themselves stay out of the prose. `allowedTags`/`literalTagContent` let the tag through
 * streamdown's sanitizer with its children treated as a plain label.
 */

const allowedTags = { [CITE_TAG]: ['source'] };
const literalTagContent = [CITE_TAG];

type CiteChipTagProps = { source?: unknown; children?: ReactNode };

function CiteChipTag({ source, children }: CiteChipTagProps) {
  const citation = typeof source === 'string' ? parseCiteSource(source) : null;
  if (!citation) {
    return null;
  }
  return <CitationChip citation={citation} label={children} />;
}

const components = { [CITE_TAG]: CiteChipTag };
const linkSafety = { enabled: true, renderModal: renderLinkConfirmation };

type CitationChipProps = { citation: Citation; label: ReactNode };

function CitationChip({ citation, label }: CitationChipProps) {
  const { copied, copy } = useCopied();
  const sources = useSourceSelection();
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const tooltipId = useId();
  const open = hovered || focused;

  // In a chat the chip opens the cited file; elsewhere (docs, dialogs) it copies the citation.
  const activate = () => {
    if (sources) {
      sources.open(citation, anchor.current ?? undefined);
    } else {
      void copy(citation.source);
    }
  };

  return (
    <span className="inline-block" onMouseEnter={() => setHovered(true)} onMouseLeave={() => setHovered(false)}>
      <button
        ref={anchor}
        type="button"
        aria-label={citation.source}
        aria-describedby={open ? tooltipId : undefined}
        onFocus={() => setFocused(true)}
        onBlur={() => setFocused(false)}
        onKeyDown={(event) => {
          if (event.key !== 'Escape') return;

          setHovered(false);
          setFocused(false);
        }}
        onClick={activate}
        className="mx-px inline-flex min-w-4 cursor-pointer items-center justify-center rounded-full bg-muted px-1 align-super font-mono text-[0.6875rem] leading-4 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
      >
        {label}
      </button>
      {open && (
        <CitationTooltip anchor={anchor} id={tooltipId}>
          {copied ? 'Copied!' : `${citation.path}:${citation.lines} · click to ${sources ? 'view' : 'copy'}`}
        </CitationTooltip>
      )}
    </span>
  );
}

// Load the catalog only for an assistant's UI fence. Keep surrounding prose
// and citation chips mounted while the block loads.
const JsonBlock = lazy(() => import('./json-render').then(module => ({ default: module.JsonBlock })));

function InteractiveBlock(props: CustomRendererProps) {
  return (
    <Suspense fallback={<span role="status">Building interface…</span>}>
      <JsonBlock {...props} />
    </Suspense>
  );
}

const plugins = { renderers: [{ language: 'json-render', component: InteractiveBlock }] };

type MarkdownProps = { children: string; className?: string; interactive?: boolean; streaming?: boolean };

export default function Markdown({ children, className, interactive, streaming }: MarkdownProps) {
  const markdown = useMemo(() => transformCitations(children), [children]);
  return (
    <Streamdown
      className={className}
      components={components}
      plugins={interactive ? plugins : undefined}
      isAnimating={streaming}
      allowedTags={allowedTags}
      literalTagContent={literalTagContent}
      linkSafety={linkSafety}
    >
      {markdown}
    </Streamdown>
  );
}
