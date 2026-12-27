import { DaemonError, type DaemonClient } from '../core/client.js';

/** Lines kept above a citation when the file is too large to return whole. */
const LEAD_LINES = 200;

export interface CitedSource {
  repo: string;
  path: string;
  content: string;
  /** First line of `content`; above 1 only when the file was too large to return whole. */
  startLine: number;
  totalLines: number;
  /** Set when the daemon's byte cap cut `content` short, possibly mid-line. */
  truncated?: boolean;
  /** Other repos holding the same path, when the citation alone could not tell them apart. */
  alsoIn?: string[];
}

export type Tools = Pick<DaemonClient, 'callTool'>;

type Repo = { key: string; root: string };
type Candidate = { repo: string; path: string };
type ReadFileResult = { content: string; start_line: number; total_lines: number; truncated?: boolean };

/* One request's reads; the signal stops them once the browser gives up on the request. */
type Reader = (candidate: Candidate, startLine: number) => Promise<CitedSource | undefined>;

/**
 * Citations carry a repo-relative path but no repo key. A leading repo key or repo root, when
 * the model added one, settles it. Otherwise every repo with the path is read, and the one whose
 * copy still has the cited lines wins; the others are named so the panel can say it was ambiguous.
 */
export async function readCitedSource(
  tools: Tools,
  path: string,
  line: number,
  signal?: AbortSignal,
): Promise<CitedSource | undefined> {
  const read: Reader = (candidate, startLine) => readFile(tools, candidate, startLine, signal);
  const repos = await listRepos(tools, signal);
  const clean = path.replace(/^\.\//, '');

  const explicit = await readEach(read, explicitCandidates(repos, clean), line, signal, true);
  if (explicit[0]) return explicit[0];

  const found = await readEach(read, repos.map((repo) => ({ repo: repo.key, path: clean })), line, signal, false);

  return pickMatch(found, line);
}

/*
 * Explicit paths stop at the first match. Otherwise read in bounded groups and
 * consume results in catalog order so timing never changes the preferred copy,
 * alternate names or the first error reported when no copy is found.
 */
async function readEach(read: Reader, candidates: Candidate[], line: number, signal: AbortSignal | undefined,
  firstOnly: boolean): Promise<CitedSource[]> {
  const found: CitedSource[] = [];
  let failure: unknown;

  const width = firstOnly ? 1 : 8;

  for (let offset = 0; offset < candidates.length; offset += width) {
    signal?.throwIfAborted();

    const group = candidates.slice(offset, offset + width);
    const results = await Promise.allSettled(group.map((candidate) => readAround(read, candidate, line)));

    signal?.throwIfAborted();

    for (const result of results) {
      if (result.status === 'rejected') failure ??= result.reason;
      else if (result.value) found.push(result.value);
    }

    if (firstOnly && found.length > 0) break;
  }

  if (found.length === 0 && failure !== undefined) throw failure;

  return found;
}

async function listRepos(tools: Tools, signal?: AbortSignal): Promise<Repo[]> {
  const repos = await tools.callTool('repos', {}, signal);
  if (!Array.isArray(repos)) return [];

  return repos
    .filter((repo) => typeof repo?.key === 'string')
    .map((repo) => ({ key: repo.key as string, root: typeof repo.root === 'string' ? repo.root : '' }));
}

/* An absolute path under a repo root (innermost root first), then a leading repo key. */
function explicitCandidates(repos: Repo[], path: string): Candidate[] {
  const byRoot = repos
    .filter((repo) => repo.root !== '')
    .sort((a, b) => b.root.length - a.root.length)
    .filter((repo) => path.startsWith(`${repo.root.replace(/\/$/, '')}/`))
    .map((repo) => ({ repo: repo.key, path: path.slice(repo.root.replace(/\/$/, '').length + 1) }));

  const byKey = repos
    .filter((repo) => path.startsWith(`${repo.key}/`))
    .map((repo) => ({ repo: repo.key, path: path.slice(repo.key.length + 1) }));

  return [...byRoot, ...byKey];
}

function pickMatch(found: CitedSource[], line: number): CitedSource | undefined {
  const best = found.find((source) => line <= source.totalLines) ?? found[0];
  if (!best) return undefined;

  const alsoIn = found.filter((source) => source !== best).map((source) => source.repo);

  return alsoIn.length > 0 ? { ...best, alsoIn } : best;
}

/*
 * The whole file when it fits the daemon's read cap; otherwise a window that starts just above
 * the cited line, or at the line itself when long lines use up the cap before reaching it. A
 * large file that now ends before the citation is read up to its end, never past it: the daemon
 * would collapse that read onto the last line.
 */
async function readAround(read: Reader, candidate: Candidate, line: number): Promise<CitedSource | undefined> {
  const whole = await read(candidate, 1);
  if (!whole) return undefined;

  const complete = !whole.truncated && lastLine(whole) >= whole.totalLines;
  if (complete || lastLine(whole) >= line) return whole;

  // A large file that shrank below the citation: its end is the closest code it still has.
  const target = Math.min(line, whole.totalLines);

  const lead = await read(candidate, Math.max(1, target - LEAD_LINES));
  if (!lead || lastLine(lead) >= target) return lead ?? whole;

  return (await read(candidate, target)) ?? lead;
}

/* The daemon reports the requested end even when its byte cap cut the content short, so count what arrived. */
function lastLine(source: CitedSource): number {
  return source.startLine + source.content.split('\n').length - 1;
}

async function readFile(tools: Tools, candidate: Candidate, startLine: number,
  signal?: AbortSignal): Promise<CitedSource | undefined> {
  const args = startLine > 1 ? { ...candidate, start_line: startLine } : candidate;

  try {
    const result = (await tools.callTool('read_file', args, signal)) as ReadFileResult;

    return {
      ...candidate,
      content: result.content,
      startLine: result.start_line || 1,
      totalLines: result.total_lines,
      ...(result.truncated ? { truncated: true } : {}),
    };
  } catch (error) {
    // Missing files, unknown repos, and paths outside a repo all mean "not here".
    if (error instanceof DaemonError && error.status < 500) return undefined;

    throw error;
  }
}
