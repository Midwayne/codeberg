import { describe, expect, it } from 'vitest';

import { DaemonError } from '../core/client.js';
import { readCitedSource } from './source-route.js';

type Files = Record<string, Record<string, string>>;

/* A daemon double: `repos` lists the keys, and `read_file` honors start_line and a byte cap like the real tool. */
function daemon(files: Files, maxBytes = Number.POSITIVE_INFINITY) {
  const reads: Record<string, unknown>[] = [];

  const callTool = async (name: string, args: Record<string, unknown>, signal?: AbortSignal) => {
    signal?.throwIfAborted();

    if (name === 'repos') return Object.keys(files).map((key) => ({ key, root: `/src/${key}` }));

    reads.push(args);

    const text = files[String(args.repo)]?.[String(args.path)];
    if (text == null) throw new DaemonError('NOT_FOUND', 'not found', 404);

    const lines = text.split('\n');
    const requested = Number(args.start_line ?? 1);

    // Like the daemon, a start past the end collapses onto the last line.
    const start = Math.min(requested, lines.length);

    const full = lines.slice(start - 1).join('\n');

    return {
      content: full.slice(0, maxBytes),
      start_line: start,
      end_line: lines.length,
      total_lines: lines.length,
      truncated: full.length > maxBytes || undefined,
    };
  };

  return { tools: { callTool }, reads };
}

const numbered = (count: number) => Array.from({ length: count }, (_, i) => `line ${i + 1}`).join('\n');

describe('readCitedSource', () => {
  it('finds a repo-relative path in whichever project repo holds it', async () => {
    const { tools } = daemon({ web: {}, core: { 'src/a.c': 'one\ntwo' } });

    expect(await readCitedSource(tools, 'src/a.c', 2)).toEqual({
      repo: 'core', path: 'src/a.c', content: 'one\ntwo', startLine: 1, totalLines: 2,
    });
  });

  it('strips a leading repo key the model added to the path', async () => {
    const { tools } = daemon({ core: { 'src/a.c': 'x' } });

    expect(await readCitedSource(tools, 'core/src/a.c', 1)).toMatchObject({ repo: 'core', path: 'src/a.c' });
  });

  it('returns nothing when no repo has the file', async () => {
    const { tools } = daemon({ core: {} });

    expect(await readCitedSource(tools, 'missing.c', 1)).toBeUndefined();
  });

  it('rereads from just above the citation when the byte cap cuts the file before it', async () => {
    const { tools, reads } = daemon({ core: { 'big.c': numbered(1000) } }, 2000);

    const source = await readCitedSource(tools, 'big.c', 900);

    expect(reads.at(-1)).toMatchObject({ start_line: 700 });
    expect(source).toMatchObject({ startLine: 700, totalLines: 1000 });
    expect(source?.content.startsWith('line 700\n')).toBe(true);
  });

  it('starts at the cited line when long lines keep the usual lead from reaching it', async () => {
    const long = Array.from({ length: 1000 }, (_, i) => `line ${i + 1} ${'x'.repeat(90)}`).join('\n');
    const { tools } = daemon({ core: { 'wide.c': long } }, 4000);

    const source = await readCitedSource(tools, 'wide.c', 900);

    expect(source?.startLine).toBe(900);
    expect(source?.content.startsWith('line 900 ')).toBe(true);
  });

  it('prefers the repo whose copy still has the cited lines, and names the other matches', async () => {
    const { tools } = daemon({ web: { 'package.json': numbered(5) }, core: { 'package.json': numbered(40) } });

    const source = await readCitedSource(tools, 'package.json', 20);

    expect(source).toMatchObject({ repo: 'core', alsoIn: ['web'] });
  });

  it('lists no other matches when only one repo has the path', async () => {
    const { tools } = daemon({ web: {}, core: { 'a.c': 'x' } });

    expect(await readCitedSource(tools, 'a.c', 1)).not.toHaveProperty('alsoIn');
  });

  it('shows the end of a large file that shrank below the cited line, not just its last line', async () => {
    const { tools } = daemon({ core: { 'big.c': numbered(1000) } }, 2000);

    const source = await readCitedSource(tools, 'big.c', 1100);

    expect(source?.startLine).toBe(800);
    expect(source?.content.endsWith('line 1000')).toBe(true);
  });

  it('flags a file whose last line the byte cap cut short, though no line is missing', async () => {
    const { tools } = daemon({ core: { 'min.js': `a\nb\n${'z'.repeat(200)}` } }, 50);

    expect(await readCitedSource(tools, 'min.js', 3)).toMatchObject({ truncated: true });
  });

  it('resolves an absolute path under a repo root', async () => {
    const { tools } = daemon({ core: { 'src/a.c': 'x' } });

    expect(await readCitedSource(tools, '/src/core/src/a.c', 1)).toMatchObject({ repo: 'core', path: 'src/a.c' });
  });

  it('keeps looking when one repo fails, and fails only when none has the file', async () => {
    const working = daemon({ b: { 'x.c': 'x' } }).tools.callTool;

    const callTool = async (name: string, args: Record<string, unknown>) => {
      if (name === 'repos') return [{ key: 'a', root: '/a' }, { key: 'b', root: '/b' }];
      if (args.repo === 'a') throw new DaemonError('INTERNAL', 'permission denied', 500);

      return working(name, args);
    };

    expect(await readCitedSource({ callTool }, 'x.c', 1)).toMatchObject({ repo: 'b' });
    await expect(readCitedSource({ callTool }, 'missing.c', 1)).rejects.toThrow('permission denied');
  });

  it('stops reading once the request is abandoned', async () => {
    const { tools, reads } = daemon({ core: { 'a.c': 'x' } });
    const controller = new AbortController();

    controller.abort();

    await expect(readCitedSource(tools, 'a.c', 1, controller.signal)).rejects.toThrow();
    expect(reads).toHaveLength(0);
  });

  it('returns the whole file when it has shrunk since the citation, not just its last line', async () => {
    const { tools, reads } = daemon({ core: { 'short.c': numbered(50) } });

    const source = await readCitedSource(tools, 'short.c', 900);

    expect(reads).toHaveLength(1);
    expect(source).toMatchObject({ startLine: 1, totalLines: 50 });
    expect(source?.content.split('\n')).toHaveLength(50);
  });

  it('keeps the first read when the whole file fits', async () => {
    const { tools, reads } = daemon({ core: { 'small.c': numbered(50) } });

    await readCitedSource(tools, 'small.c', 50);

    expect(reads).toHaveLength(1);
  });

  it('surfaces daemon failures instead of reporting the file missing', async () => {
    const callTool = async (name: string) => {
      if (name === 'repos') return [{ key: 'core' }];

      throw new DaemonError('INTERNAL', 'indexer crashed', 500);
    };

    await expect(readCitedSource({ callTool }, 'a.c', 1)).rejects.toThrow('indexer crashed');
  });
});

describe('multi-repo citation reads', () => {
  const keys = Array.from({ length: 20 }, (_, index) => 'repo' + index);
  const repos = keys.map((key) => ({ key }));

  it('overlaps a bounded number of reads and keeps catalog order when the first finishes late', async () => {
    let pending = 0;
    let peak = 0;

    const callTool = async (name: string, args: Record<string, unknown>) => {
      if (name === 'repos') return repos;

      pending++;
      peak = Math.max(peak, pending);

      if (args.repo === keys[0]) await new Promise<void>((resolve) => setImmediate(resolve));
      pending--;

      return { content: 'hello', total_lines: 1, start_line: 1 };
    };

    const source = await readCitedSource({ callTool }, 'main.ts', 1);

    expect(peak).toBeGreaterThan(1);
    expect(peak).toBeLessThanOrEqual(8);
    expect(source).toMatchObject({ repo: keys[0], alsoIn: keys.slice(1) });
  });

  it('reports the first catalog error when a later failure arrives sooner', async () => {
    const callTool = async (name: string, args: Record<string, unknown>) => {
      if (name === 'repos') return repos;

      if (args.repo === keys[0]) await new Promise<void>((resolve) => setImmediate(resolve));

      throw new Error(String(args.repo));
    };

    await expect(readCitedSource({ callTool }, 'main.ts', 1)).rejects.toThrow('repo0');
  });

  it('starts no more reads after an in-flight group is cancelled', async () => {
    const controller = new AbortController();
    let reads = 0;

    const callTool = async (name: string) => {
      if (name === 'repos') return repos;

      reads++;
      await Promise.resolve();
      controller.abort(new Error('abandoned'));

      return { content: 'hello', total_lines: 1, start_line: 1 };
    };

    await expect(readCitedSource({ callTool }, 'main.ts', 1, controller.signal)).rejects.toThrow('abandoned');
    expect(reads).toBeLessThanOrEqual(8);
  });
});
