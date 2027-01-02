import { readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, normalize, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const SRC_DIR = join(ROOT, 'src');
const ALLOWED_ROOT_FILES = new Set(['main.tsx', 'vite-env.d.ts']);
const FORBIDDEN_FROM_SHARED = ['features/', 'app/', 'docs/', 'demo/'];
const IMPORT_PATTERN =
  /(?:^|\n)\s*(?:import|export)\s+(?:type\s+)?(?:[^;'"]*?\bfrom\s+)?['"]([^'"]+)['"]|\bimport\s*\(\s*['"]([^'"]+)['"]\s*\)/g;

function walk(dir, files = []) {
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) {
      walk(full, files);
    } else {
      files.push(relative(SRC_DIR, full).replaceAll('\\', '/'));
    }
  }

  return files;
}

function isProdSource(rel) {
  return (rel.endsWith('.ts') || rel.endsWith('.tsx')) && !/\.test\.tsx?$/.test(rel);
}

function resolveImport(srcRel, rawSpec, allSet) {
  const spec = rawSpec.split('?')[0];
  if (!spec.startsWith('./') && !spec.startsWith('../') && !spec.startsWith('@/')) {
    return undefined;
  }

  const normalized = spec.endsWith('.js') ? spec.slice(0, -3) : spec;
  const base = normalized.startsWith('@/')
    ? normalized.slice(2)
    : normalize(join(dirname(srcRel), normalized)).replaceAll('\\', '/');

  for (const cand of [base, `${base}.ts`, `${base}.tsx`, `${base}/index.ts`, `${base}/index.tsx`]) {
    if (allSet.has(cand)) return cand;
  }

  return undefined;
}

function extractImports(srcRel, allSet) {
  const text = readFileSync(join(SRC_DIR, srcRel), 'utf8');
  const targets = new Set();

  for (const match of text.matchAll(IMPORT_PATTERN)) {
    const spec = match[1] ?? match[2];
    if (!spec) continue;

    const target = resolveImport(srcRel, spec, allSet);
    if (target && target !== srcRel) targets.add(target);
  }

  return targets;
}

function findCycles(nodes, graph) {
  let nextIndex = 0;
  const index = new Map();
  const lowlink = new Map();
  const stack = [];
  const onStack = new Set();
  const cycles = [];

  function visit(node) {
    index.set(node, nextIndex);
    lowlink.set(node, nextIndex);
    nextIndex += 1;
    stack.push(node);
    onStack.add(node);

    for (const neighbor of graph.get(node) ?? []) {
      if (!index.has(neighbor)) {
        visit(neighbor);
        lowlink.set(node, Math.min(lowlink.get(node), lowlink.get(neighbor)));
      } else if (onStack.has(neighbor)) {
        lowlink.set(node, Math.min(lowlink.get(node), index.get(neighbor)));
      }
    }

    if (lowlink.get(node) !== index.get(node)) return;

    const component = [];
    while (true) {
      const current = stack.pop();
      onStack.delete(current);
      component.push(current);
      if (current === node) break;
    }

    if (component.length > 1) cycles.push(component.sort());
  }

  for (const node of nodes) {
    if (!index.has(node)) visit(node);
  }

  return cycles;
}

function checkLayout(allFiles, prodFiles, errors) {
  for (const entry of readdirSync(SRC_DIR)) {
    const full = join(SRC_DIR, entry);
    if (!statSync(full).isDirectory() && !ALLOWED_ROOT_FILES.has(entry)) {
      errors.push(`Unexpected file at src/ root: ${entry}`);
    }
  }

  const stemsByDir = new Map();
  for (const rel of prodFiles) {
    const stem = rel.replace(/\.tsx?$/, '');
    const list = stemsByDir.get(stem) ?? [];
    list.push(rel);
    stemsByDir.set(stem, list);
  }

  for (const [stem, files] of stemsByDir) {
    if (files.length > 1) {
      errors.push(`Duplicate .ts/.tsx stem '${stem}': ${files.join(', ')}`);
    }
  }
}

function main() {
  const allFiles = walk(SRC_DIR).sort();
  const allSet = new Set(allFiles);
  const prodFiles = allFiles.filter(isProdSource);
  const errors = [];

  checkLayout(allFiles, prodFiles, errors);

  const graph = new Map();
  for (const rel of prodFiles) {
    const targets = extractImports(rel, allSet);
    graph.set(rel, [...targets].sort());

    for (const target of targets) {
      if (rel.startsWith('shared/') && FORBIDDEN_FROM_SHARED.some((prefix) => target.startsWith(prefix))) {
        errors.push(`Layer violation: ${rel} imports ${target}`);
      }

      if (!rel.startsWith('demo/') && target.startsWith('demo/')) {
        errors.push(`Demo leakage: ${rel} imports ${target}`);
      }
    }
  }

  for (const cycle of findCycles(prodFiles, graph)) {
    errors.push(`Circular dependency (${cycle.length} files): ${cycle.join(' <-> ')}`);
  }

  if (errors.length > 0) {
    console.error(`Architecture check failed (${errors.length} issue(s)):\n`);
    for (const err of errors) console.error(`  - ${err}`);
    process.exit(1);
  }

  console.log(`Architecture check passed (${prodFiles.length} production files, 0 cycles, 0 violations).`);
}

main();
