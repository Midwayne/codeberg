import {
  ActionBindingSchema, applySpecPatch, createStateStore, getByPath, parseSpecStreamLine,
  validateSpec, VisibilityConditionSchema, type Spec,
} from '@json-render/core';
import { parse, OBJ, ARR } from 'partial-json';
import { z } from 'zod';

import { registry } from './ui-registry';

const actions = new Set(['setState', 'pushState', 'removeState', 'validateForm', 'push', 'pop']);
const action = ActionBindingSchema.refine(binding => actions.has(binding.action));
const events = z.record(z.string(), z.union([action, z.array(action).max(16)]));
const data = z.record(z.string(), z.unknown());
const element = z.strictObject({
  type: z.string().refine(name => Object.hasOwn(registry, name)),
  props: data.default({}),
  children: z.array(z.string()).default([]),
  slots: z.record(z.string(), z.array(z.string())).optional(),
  visible: VisibilityConditionSchema.optional(),
  on: events.optional(),
  watch: events.optional(),
  repeat: z.strictObject({ statePath: z.string().startsWith('/'), key: z.string().optional() }).optional(),
});

const schema = z.strictObject({
  root: z.string(),
  state: data.optional(),
  elements: z.record(z.string(), element),
});

// Bound actual expansion, including cycles, shared subtrees and repeated children.
function bounded(spec: Spec, streaming: boolean) {
  let remaining = 1500;

  function visit(key: string, depth: number, copies: number): boolean {
    remaining -= copies;
    if (remaining < 0 || depth > 24 || !Object.hasOwn(spec.elements, key)) return false;

    const node = spec.elements[key]!;
    // A generated modal must be opened by a local interaction, never by loading a chat.
    if (node.type === 'Dialog' || node.type === 'Drawer') {
      const path = node.props.openPath;

      if (typeof path !== 'string' || !path.startsWith('/') || getByPath(spec.state ?? {}, path)) return false;
    }

    const multiplier = node.repeat ? copies * 100 : copies;
    const children = [...node.children ?? [], ...Object.values(node.slots ?? {}).flat()];

    if (streaming) node.children = node.children?.filter(child => Object.hasOwn(spec.elements, child));

    return children.every(child =>
      (streaming && !Object.hasOwn(spec.elements, child)) || visit(child, depth + 1, multiplier),
    );
  }

  return visit(spec.root, 0, 1);
}

function safeData(value: unknown, depth = 0, budget = { left: 12000 }): boolean {
  if (--budget.left < 0 || depth > 40) return false;
  if (typeof value === 'number') return Number.isFinite(value);
  if (!value || typeof value !== 'object') return true;
  if (Array.isArray(value) && value.length > 100) return false;

  return Object.entries(value).every(([key, child]) =>
    !['__proto__', 'constructor', 'prototype'].includes(key) && safeData(child, depth + 1, budget),
  );
}

// Streamdown supplies the accumulated fence text, including on history replay.
// Rebuild from complete lines so edits or aborted turns never share a compiler.
function readBlock(code: string, streaming: boolean) {
  const lines = code.trimStart().split('\n');

  if (!parseSpecStreamLine(lines[0] ?? '')) {
    return streaming ? parse(code, OBJ | ARR) : JSON.parse(code);
  }

  const spec: Spec = { root: '', elements: {} };

  for (const [index, line] of lines.entries()) {
    if (!line.trim()) continue;

    const patch = parseSpecStreamLine(line);

    if (!patch && streaming && index === lines.length - 1) break;
    if (!patch || patch.op !== 'add' || typeof patch.path !== 'string' || !Object.hasOwn(patch, 'value')) return null;
    if (!/^\/(root|state|elements\/[\w.-]+)$/.test(patch.path)) return null;
    if (Object.hasOwn(Object.prototype, patch.path.slice('/elements/'.length))) return null;

    applySpecPatch(spec, patch);
  }

  return spec;
}

export function parseSpec(code: string, streaming: boolean) {
  if (code.length > 100_000) return null;

  try {
    const raw = readBlock(code, streaming);

    if (!safeData(raw)) return null;

    const spec = schema.parse(raw);

    if (!bounded(spec, streaming) || !validateSpec(spec).valid) return null;

    return spec;
  } catch {
    return null;
  }
}

// Keep watcher cascades and repeat lists bounded after the initial render too.
export function localStore(state: Spec['state']) {
  const store = createStateStore(state);
  let writes = 0;
  let since = Date.now();

  function set(path: string, value: unknown) {
    if (Date.now() - since > 1000) {
      since = Date.now();
      writes = 0;
    }

    if (++writes > 100 || typeof path !== 'string' || !path.startsWith('/')) return;
    if (path.split('/').length > 32 || !safeData(value)) return;

    store.set(path, value);
  }

  function update(updates: Record<string, unknown>) {
    for (const [path, value] of Object.entries(updates)) set(path, value);
  }

  return { ...store, set, update };
}
