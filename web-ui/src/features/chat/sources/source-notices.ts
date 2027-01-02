import { HttpError } from '@/shared/api/http';

/** The file behind a citation, as `/api/source` returns it. */
export type CitedSource = {
  repo: string;
  path: string;
  content: string;
  startLine: number;
  totalLines: number;
  /** Set when the read limit cut the content short, possibly mid-line. */
  truncated?: boolean;
  /** Other repos holding the same path; the server picked the one whose copy has the cited lines. */
  alsoIn?: string[];
};

/*
 * Citations in older answers point at the code as it was then. These explain, in the
 * reader's terms, why an old citation no longer lines up with the current file.
 */

const CHANGED = 'It has changed since this answer.';

/** A note when the cited lines now begin past the end of the file; undefined while they still exist. */
export function pastEndNotice(source: CitedSource, range: { start: number; end: number }): string | undefined {
  if (range.start <= source.totalLines) return undefined;

  if (range.start === range.end) return `Line ${range.start} is past the end of this file. ${CHANGED}`;

  return `Lines ${range.start}–${range.end} are past the end of this file. ${CHANGED}`;
}

/** The message for a failed read; a missing file is most often one moved or deleted after the answer. */
export function sourceErrorMessage(error: unknown): string {
  if (error instanceof HttpError && error.status === 404) {
    return 'This file is no longer in the project. It may have been moved or deleted since this answer.';
  }

  return error instanceof Error ? error.message : String(error);
}

/** A note when other repos hold the same path; the server showed the copy that has the cited lines. */
export function alsoInNotice(source: CitedSource): string | undefined {
  if (!source.alsoIn?.length) return undefined;

  return `Showing the copy in ${source.repo}. This path also exists in ${source.alsoIn.join(', ')}.`;
}
