import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it } from 'vitest';
import { execFileAsync, repositoryVersions } from './repositories.js';

it('keeps the current commit in freshness reads while full versions include the branch', async () => {
  const cwd = await mkdtemp(join(tmpdir(), 'codeberg-versions-'));
  const git = (...args: string[]) => execFileAsync('git', args, { cwd });

  try {
    await git('init', '--initial-branch=sample');

    for (const message of ['first', 'next']) {
      await git(
        '-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.invalid',
        'commit', '--no-gpg-sign', '--allow-empty', '-m', message,
      );

      const { stdout } = await git('rev-parse', 'HEAD');
      const version = { path: cwd, commit: stdout.trim() };

      expect(await repositoryVersions([cwd], { includeBranch: false })).toEqual([version]);
      expect(await repositoryVersions([cwd])).toEqual([{ ...version, branch: 'sample' }]);
    }
  } finally {
    await rm(cwd, { recursive: true, force: true });
  }
});
