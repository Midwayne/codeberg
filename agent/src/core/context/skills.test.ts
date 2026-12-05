import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

import { discoverSkills, parseSkillDocument, publishSkills } from './skills.js';
import { ContextStore } from './store.js';

describe('parseSkillDocument', () => {
  it('reads a folded description and falls back to the directory name', () => {
    const parsed = parseSkillDocument(
      `---
name: review-diff
description: >
  Summarize risk
  in a diff.
---

# Review

Do the thing.
`,
      'fallback',
    );

    expect(parsed).toEqual({
      name: 'review-diff',
      description: 'Summarize risk in a diff.',
    });
  });

  it('uses the first paragraph when frontmatter has no description', () => {
    const parsed = parseSkillDocument('# Title\n\nCheck callers before editing.\n', 'review');
    expect(parsed).toEqual({
      name: 'review',
      description: 'Check callers before editing.',
    });
  });

  it('rejects a YAML alias instead of expanding it', () => {
    const parsed = parseSkillDocument(
      `---
name: &id review
description: *id
---

Check callers before editing.
`,
      'fallback',
    );

    expect(parsed).toEqual({
      name: 'fallback',
      description: 'Check callers before editing.',
    });
  });

  it('skips a file with no description', () => {
    expect(parseSkillDocument('---\nname: empty\n---\n# only a heading\n', 'empty')).toBeNull();
  });
});

describe('discoverSkills', () => {
  it('reads ~/.agents/skills, ~/.codeberg/skills, then project storage, later ones winning', async () => {
    const home = mkdtempSync(join(tmpdir(), 'cberg-skills-home-'));
    const project = mkdtempSync(join(tmpdir(), 'cberg-skills-proj-'));
    const projectHome = mkdtempSync(join(tmpdir(), 'cberg-skills-phome-'));
    writeSkill(join(home, '.agents', 'skills', 'review'), 'review', 'from agents');
    writeSkill(join(home, '.agents', 'skills', 'notes'), 'notes', 'take notes');
    writeSkill(join(home, '.codeberg', 'skills', 'review'), 'review', 'from codeberg');
    writeSkill(join(home, '.cursor', 'skills', 'cursor-only'), 'cursor-only', 'not read');
    writeSkill(join(project, '.codeberg', 'skills', 'repo-only'), 'repo-only', 'not read');
    writeSkill(join(project, '.agents', 'skills', 'repo-agents'), 'repo-agents', 'not read');
    writeSkill(join(projectHome, 'skills', 'project-only'), 'project-only', 'from project');
    writeSkill(join(projectHome, 'skills', 'notes'), 'notes', 'project notes');

    const found = await discoverSkills({
      env: { CODEBERG_ROOTS: `repo\t${project}`, CODEBERG_PROJECT_HOME: projectHome },
      userRoots: [join(home, '.agents', 'skills'), join(home, '.codeberg', 'skills')],
    });

    expect(found.map((skill) => skill.name)).toEqual(['notes', 'project-only', 'review']);
    expect(found.find((skill) => skill.name === 'review')?.description).toBe('from codeberg');
    expect(found.find((skill) => skill.name === 'notes')?.description).toBe('project notes');
  });

  it('publishes an index and allows the skill directory', async () => {
    const home = mkdtempSync(join(tmpdir(), 'cberg-skills-pub-'));
    writeSkill(join(home, 'review'), 'review', 'from user');
    const store = ContextStore.open(mkdtempSync(join(tmpdir(), 'cberg-skills-ctx-')));
    const skills = await publishSkills(store, { env: {}, userRoots: [home] });

    expect(skills.map((skill) => skill.name)).toEqual(['review']);
    const index = readFileSync(join(store.root, 'skills', 'INDEX.md'), 'utf8');
    expect(index).toContain('## review');
    expect(index).toContain(skills[0]!.file);
    expect(store.resolve(skills[0]!.file)).toBe(realpathSync(skills[0]!.file));
  });

  it('removes a stale index once the project turns every skill off', async () => {
    const home = mkdtempSync(join(tmpdir(), 'cberg-skills-off-'));
    const project = join(home, 'project');
    const env = { CODEBERG_PROJECT_HOME: project };
    const store = ContextStore.open(mkdtempSync(join(tmpdir(), 'cberg-skills-ctx-')));

    writeSkill(join(home, 'review'), 'review', 'from user');
    await publishSkills(store, { env, userRoots: [home] });

    mkdirSync(project, { recursive: true });
    writeFileSync(join(project, 'skills-disabled.json'), JSON.stringify({ disabled: ['review'] }));

    expect(await publishSkills(store, { env, userRoots: [home] })).toEqual([]);
    expect(existsSync(join(store.root, 'skills', 'INDEX.md'))).toBe(false);
  });
});

function writeSkill(dir: string, name: string, description: string): void {
  mkdirSync(dir, { recursive: true });
  writeFileSync(
    join(dir, 'SKILL.md'),
    `---\nname: ${name}\ndescription: ${description}\n---\n\nBody for ${name}.\n`,
  );
}
