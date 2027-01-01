import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';

import { SourceLines, sourceLines } from './source-lines';
import { citationRange } from '../../lib/citations';

const source = (content: string, startLine = 1) => ({ repo: 'core', path: 'a.c', content, startLine, totalLines: 99 });

describe('sourceLines', () => {
  it('numbers a windowed read from its first line and marks only the cited span', () => {
    const lines = sourceLines(source('a\nb\nc\nd', 10), { start: 11, end: 12 });

    expect(lines.map((line) => [line.number, line.cited])).toEqual([[10, false], [11, true], [12, true], [13, false]]);
  });

  it('adds no empty row for the final newline but keeps blank lines inside the file', () => {
    expect(sourceLines(source('a\n\nb\n'), { start: 1, end: 1 }).map((line) => line.text)).toEqual(['a', '', 'b']);
  });

  it('highlights the cited rows as marked text', () => {
    const html = renderToStaticMarkup(<SourceLines source={source('keep\ncited\nkeep')} range={{ start: 2, end: 2 }} />);

    expect(html.match(/<mark[^>]*>([^<]*)<\/mark>/g)).toEqual([expect.stringContaining('cited')]);
  });
});

describe('citationRange', () => {
  it('reads a span, and a single line as a one-line span', () => {
    expect(citationRange({ source: 'a.c:12-40', path: 'a.c', lines: '12-40' })).toEqual({ start: 12, end: 40 });
    expect(citationRange({ source: 'a.c:7', path: 'a.c', lines: '7' })).toEqual({ start: 7, end: 7 });
  });
});
