import { describe, expect, it } from 'vitest';

import { alsoInNotice, pastEndNotice, sourceErrorMessage } from './source-notices';
import { HttpError } from '@/shared/api/http';

const source = { repo: 'core', path: 'a.c', content: 'a\nb', startLine: 1, totalLines: 50 };

describe('pastEndNotice', () => {
  it('names the whole cited span when it now starts past the end of the file', () => {
    const notice = pastEndNotice(source, { start: 900, end: 910 });

    expect(notice).toMatch(/^Lines 900–910 /);
  });

  it('names a single line on its own', () => {
    expect(pastEndNotice(source, { start: 51, end: 51 })).toMatch(/^Line 51 /);
  });

  it('stays quiet while the cited lines still begin inside the file', () => {
    expect(pastEndNotice(source, { start: 50, end: 60 })).toBeUndefined();
  });
});

describe('alsoInNotice', () => {
  it('names the repo shown and every other repo with the same path', () => {
    const notice = alsoInNotice({ ...source, alsoIn: ['web', 'api'] }) ?? '';

    expect(notice).toContain('core');
    expect(notice).toContain('web');
    expect(notice).toContain('api');
  });

  it('stays quiet when only one repo had the path', () => {
    expect(alsoInNotice(source)).toBeUndefined();
    expect(alsoInNotice({ ...source, alsoIn: [] })).toBeUndefined();
  });
});

describe('sourceErrorMessage', () => {
  it('replaces the server text for a missing file', () => {
    const serverText = 'a.c was not found in this project.';

    expect(sourceErrorMessage(new HttpError(serverText, 404))).not.toBe(serverText);
  });

  it('keeps the server message for other failures', () => {
    expect(sourceErrorMessage(new HttpError('Code search is not available.', 503))).toBe('Code search is not available.');
  });
});
