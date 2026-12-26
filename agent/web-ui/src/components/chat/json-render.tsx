import type { Spec } from '@json-render/core';
import { JSONUIProvider, Renderer } from '@json-render/react';
import { Component, useMemo, type ReactNode } from 'react';

import { registry } from './ui-registry';
import { localStore, parseSpec } from './ui-spec';

class BlockBoundary extends Component<{ children: ReactNode; fallback: ReactNode }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    return this.state.failed ? this.props.fallback : this.props.children;
  }
}

function Interface({ spec, streaming }: { spec: Spec; streaming: boolean }) {
  const store = useMemo(() => localStore(spec.state), [spec]);

  return (
    <div className="my-3 min-w-0 overflow-x-auto text-sm" inert={streaming} aria-busy={streaming}>
      <JSONUIProvider registry={registry} store={store}>
        <Renderer registry={registry} spec={spec} loading={streaming} />
      </JSONUIProvider>
    </div>
  );
}

export function JsonBlock({ code, isIncomplete }: { code: string; isIncomplete: boolean }) {
  const spec = useMemo(() => parseSpec(code, isIncomplete), [code, isIncomplete]);
  const fallback = isIncomplete
    ? <span role="status" className="text-sm text-muted-foreground">Building interface…</span>
    : <pre className="overflow-auto"><code>{code}</code></pre>;

  if (!spec) return fallback;

  return (
    <BlockBoundary key={isIncomplete ? 'preview' : code} fallback={fallback}>
      <Interface spec={spec} streaming={isIncomplete} />
    </BlockBoundary>
  );
}

export const plugins = { renderers: [{ language: 'json-render', component: JsonBlock }] };
