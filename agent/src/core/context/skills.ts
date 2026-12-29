import { readdir, readFile, rm } from 'node:fs/promises';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { parseSkillDocument } from './skill-document.js';
import { disabledNamesFile, parseDisabledNames } from '../disabled-names.js';

import { codebergHome } from '../paths.js';
import type { ContextStore } from './store.js';

/** A discovered Agent Skill (SKILL.md). The prompt receives name and
 *  description only; the file itself is read on demand. */
export interface SkillSummary {
  name: string;
  description: string;
  /** Absolute path to SKILL.md. */
  file: string;
  /** Directory that holds SKILL.md and any bundled scripts. */
  dir: string;
  /** True when the selected project turned the skill off; set only with `includeDisabled`. */
  disabled?: boolean;
}

interface DiscoverSkillsOptions {
  env?: NodeJS.ProcessEnv;
  /** Global skill roots, later ones overriding the same name. Defaults to
   *  ~/.agents/skills, then $CODEBERG_HOME/skills (~/.codeberg/skills). */
  userRoots?: readonly string[];
  /** Also return skills the project turned off, marked `disabled`. Settings lists them. */
  includeDisabled?: boolean;
  signal?: AbortSignal;
}

const SKIP_DIRS = new Set(['node_modules', '.git', 'dist', 'build']);
const MAX_DEPTH = 5;

/**
 * Find SKILL.md files in ~/.agents/skills, ~/.codeberg/skills, then the
 * selected project's storage (`$CODEBERG_PROJECT_HOME/skills`). Later roots
 * override the same name, so a project skill wins over a global one.
 * Repository folders are not searched.
 */
export async function discoverSkills(opts: DiscoverSkillsOptions = {}): Promise<SkillSummary[]> {
  const { signal } = opts;
  const env = opts.env ?? process.env;
  const roots = [
    ...(opts.userRoots ?? defaultUserSkillRoots(env)),
    ...(env.CODEBERG_PROJECT_HOME ? [join(env.CODEBERG_PROJECT_HOME, 'skills')] : []),
  ];

  const byName = new Map<string, SkillSummary>();
  for (const root of roots) {
    const files = await findSkillFiles(root, signal);
    for (const file of files) {
      signal?.throwIfAborted();

      let text: string;
      try {
        text = await readFile(file, { encoding: 'utf8', signal });
      } catch {
        signal?.throwIfAborted();
        continue;
      }

      const parsed = parseSkillDocument(text, dirname(file).split(/[/\\]/).pop() || '');
      if (!parsed) continue;

      byName.set(parsed.name, {
        name: parsed.name,
        description: parsed.description,
        file,
        dir: dirname(file),
      });
    }
  }

  const disabled = await disabledSkills(env, signal);
  const skills = [...byName.values()]
    .map((skill) => (disabled.has(skill.name) ? { ...skill, disabled: true } : skill))
    .filter((skill) => opts.includeDisabled || !skill.disabled);

  return skills.sort((a, b) => a.name.localeCompare(b.name));
}

/** Skills the selected project turned off; a missing or invalid list turns none off. */
async function disabledSkills(env: NodeJS.ProcessEnv, signal?: AbortSignal): Promise<Set<string>> {
  if (!env.CODEBERG_PROJECT_HOME) return new Set();

  const file = disabledNamesFile(env.CODEBERG_PROJECT_HOME, 'skills');
  const text = await readFile(file, { encoding: 'utf8', signal }).catch(() => null);
  signal?.throwIfAborted();

  return new Set(parseDisabledNames(text));
}

/** Discover skills, allow their directories, and write `skills/INDEX.md`; with none, remove a stale index. */
export async function publishSkills(
  store: ContextStore,
  opts: DiscoverSkillsOptions = {},
): Promise<SkillSummary[]> {
  const skills = await discoverSkills(opts);
  for (const skill of skills) {
    store.allow(skill.dir);
  }

  if (skills.length === 0) {
    await rm(join(store.root, 'skills', 'INDEX.md'), { force: true });

    return skills;
  }

  const index = skills
    .map((skill) => `## ${skill.name}\n${skill.description}\n${skill.file}\n`)
    .join('\n');
  await store.writeRel('skills/INDEX.md', index);

  return skills;
}

function defaultUserSkillRoots(env: NodeJS.ProcessEnv): string[] {
  // Both folders use the same home: codebergHome falls back to homedir() as well.
  return [join(homedir(), '.agents', 'skills'), join(codebergHome(env), 'skills')];
}

async function findSkillFiles(root: string, signal?: AbortSignal): Promise<string[]> {
  const out: string[] = [];
  await walk(root, 0, out, signal);

  return out;
}

async function walk(dir: string, depth: number, out: string[], signal?: AbortSignal): Promise<void> {
  signal?.throwIfAborted();
  if (depth > MAX_DEPTH) return;

  let entries;
  try {
    entries = await readdir(dir, { withFileTypes: true });
  } catch {
    return;
  }

  for (const entry of entries) {
    if (SKIP_DIRS.has(entry.name)) continue;

    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      await walk(path, depth + 1, out, signal);
    } else if (entry.isFile() && entry.name === 'SKILL.md') {
      out.push(path);
    }
  }
}

export { parseSkillDocument } from './skill-document.js';
