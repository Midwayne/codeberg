import { useLayoutEffect, useMemo, useRef, type RefObject } from 'react';

import type { CitedSource } from './use-cited-source';

export type SourceLine = { number: number; text: string; cited: boolean };

/* Numbered lines of the returned content, marking the cited span. A file's final newline adds no empty row. */
export function sourceLines(source: CitedSource, range: { start: number; end: number }): SourceLine[] {
  const texts = source.content.split('\n');
  if (texts.length > 1 && texts.at(-1) === '') texts.pop();

  return texts.map((text, index) => {
    const number = source.startLine + index;

    return { number, text, cited: number >= range.start && number <= range.end };
  });
}

type SourceLinesProps = { source: CitedSource; range: { start: number; end: number } };

/** The file with a line gutter; the cited lines are highlighted and scrolled into view. */
export function SourceLines({ source, range }: SourceLinesProps) {
  const scroller = useRef<HTMLDivElement>(null);
  const firstCited = useRef<HTMLSpanElement>(null);

  // Stable across re-renders, so the jump below runs once per opened citation, not on every render.
  const { start, end } = range;
  const lines = useMemo(() => sourceLines(source, { start, end }), [source, start, end]);
  const citedIndex = lines.findIndex((line) => line.cited);

  useLayoutEffect(() => {
    const container = scroller.current;
    const target = firstCited.current;
    if (!container || !target) return;

    // Scroll only this pane; scrollIntoView would also move the transcript behind it.
    container.scrollTop = Math.max(0, target.offsetTop - container.clientHeight / 3);
  }, [lines]);

  const width = `${String(lines.at(-1)?.number ?? 1).length}ch`;

  return (
    <div ref={scroller} className="ui-lazy-content relative min-h-0 flex-1 overflow-auto">
      <pre className="min-w-max py-2 font-mono text-xs leading-5 text-foreground">
        {lines.map((line, index) => (
          <SourceRow key={line.number} line={line} width={width} rowRef={index === citedIndex ? firstCited : undefined} />
        ))}
      </pre>
    </div>
  );
}

type SourceRowProps = { line: SourceLine; width: string; rowRef?: RefObject<HTMLSpanElement | null> };

function SourceRow({ line, width, rowRef }: SourceRowProps) {
  const tone = line.cited ? 'border-primary bg-primary/10' : 'border-transparent';
  const Text = line.cited ? 'mark' : 'span';

  return (
    <span ref={rowRef} data-cited={line.cited || undefined} className={`flex border-l-2 pr-4 ${tone}`}>
      <span
        aria-hidden
        style={{ width }}
        className={`box-content shrink-0 pr-3 pl-2 text-right select-none ${line.cited ? 'text-foreground' : 'text-muted-foreground/70'}`}
      >
        {line.number}
      </span>
      <Text className="bg-transparent whitespace-pre text-inherit">{line.text || ' '}</Text>
    </span>
  );
}
