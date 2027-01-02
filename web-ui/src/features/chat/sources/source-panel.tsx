import { Check, Copy, X } from 'lucide-react';
import { useEffect, useRef, type RefObject } from 'react';

import { SourceLines } from './source-lines';
import { SourceSkeleton } from './source-skeleton';
import { alsoInNotice, pastEndNotice } from './source-notices';
import { useSourceSelection } from './source-selection';
import { ResizeHandle, usePanelWidth } from '@/shared/ui/resize-handle';
import { useCitedSource, type CitedSource, type CitedSourceState } from './use-cited-source';
import { citationRange, type Citation } from './citations';
import { useCopied } from '@/shared/hooks/use-copied';

/** The cited file beside the transcript, with the cited lines highlighted. */
export function SourcePanel() {
  const selection = useSourceSelection();
  if (!selection?.citation) return null;

  return <OpenSourcePanel citation={selection.citation} onClose={selection.close} />;
}

type OpenSourcePanelProps = { citation: Citation; onClose: () => void };

function OpenSourcePanel({ citation, onClose }: OpenSourcePanelProps) {
  const closeRef = useRef<HTMLButtonElement>(null);
  const range = citationRange(citation);
  const state = useCitedSource(citation, range.start);
  const resize = usePanelWidth('source');

  // Focus follows each newly opened citation so Escape and the close button are one key away.
  useEffect(() => closeRef.current?.focus({ preventScroll: true }), [citation.source]);

  return (
    <aside
      aria-label="Source"
      onKeyDown={(event) => event.key === 'Escape' && onClose()}
      style={resize.style}
      className="activity-panel absolute inset-y-0 right-0 z-40 flex w-[min(40rem,100%)] flex-col border-l border-border bg-background shadow-xl lg:relative lg:z-auto lg:w-[var(--panel-width)] lg:max-w-[50vw] lg:shrink-0 lg:shadow-none"
    >
      <ResizeHandle {...resize.handle} label="Resize source panel" from="lg" />

      <SourcePanelHeader citation={citation} state={state} closeRef={closeRef} onClose={onClose} />

      <SourceBody state={state} range={range} name={citation.path.split('/').at(-1) ?? citation.path} />
    </aside>
  );
}

type HeaderProps = {
  citation: Citation;
  state: CitedSourceState;
  closeRef: RefObject<HTMLButtonElement | null>;
  onClose: () => void;
};

function SourcePanelHeader({ citation, state, closeRef, onClose }: HeaderProps) {
  const { copied, copy } = useCopied();
  const name = citation.path.split('/').at(-1) ?? citation.path;
  const button = 'inline-flex size-8 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring';

  return (
    <header className="flex shrink-0 items-start gap-1 border-b border-border px-4 py-3">
      <div className="min-w-0 flex-1">
        <h2 className="truncate font-mono text-sm font-medium text-foreground">{name}</h2>
        <p className="truncate font-mono text-xs text-muted-foreground" title={citation.source}>
          {citation.path}:{citation.lines}
        </p>
        {state.status === 'ready' && <VersionNote source={state.source} />}
      </div>

      <button type="button" aria-label={copied ? 'Copied' : 'Copy citation'} onClick={() => void copy(citation.source)} className={button}>
        {copied ? <Check aria-hidden className="size-4" /> : <Copy aria-hidden className="size-4" />}
      </button>

      <button ref={closeRef} type="button" aria-label="Close source" onClick={() => onClose()} className={button}>
        <X aria-hidden className="size-4" />
      </button>
    </header>
  );
}

/*
 * Citations keep only a path and lines, so the panel always shows today's file; say so, since an
 * older answer may have cited different code. Large files come back as a window; say which part.
 */
function VersionNote({ source }: { source: CitedSource }) {
  // Raw line count, trailing empty line included, matches how the daemon counts totalLines.
  const last = source.startLine + source.content.split('\n').length - 1;
  const partial = source.startLine > 1 || last < source.totalLines;

  // Every line present but the read limit still cut one (a minified file's single huge line).
  const cutLine = !partial && source.truncated;

  return (
    <p className="mt-1 text-xs text-muted-foreground">
      Current version of the file
      {partial && ` · showing lines ${source.startLine}–${Math.min(last, source.totalLines)} of ${source.totalLines}`}
      {cutLine && ` · line ${last} is cut off`}
    </p>
  );
}

type SourceBodyProps = { state: CitedSourceState; range: { start: number; end: number }; name: string };

function SourceBody({ state, range, name }: SourceBodyProps) {
  if (state.status === 'loading') return <SourceSkeleton name={name} />;

  if (state.status === 'error') {
    return <p role="alert" className="px-4 py-3 text-xs text-muted-foreground">{state.message}</p>;
  }

  const notices = [alsoInNotice(state.source), pastEndNotice(state.source, range)].filter(Boolean);

  return (
    <>
      {notices.map((notice) => (
        <p key={notice} role="status" className="shrink-0 border-b border-border bg-muted/50 px-4 py-2 text-xs text-muted-foreground">
          {notice}
        </p>
      ))}

      <SourceLines source={state.source} range={range} />
    </>
  );
}
