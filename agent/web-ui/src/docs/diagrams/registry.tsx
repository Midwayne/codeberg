import type { ComponentType } from 'react';
import { ContextWindowDiagram } from './context-window';
import { RankingDiagram } from './ranking';
import { SubagentsDiagram } from './subagents';

/** Bespoke visualizations, placed in a page with `::: diagram <name>`. */
const diagrams: Record<string, ComponentType<{ caption: string }>> = {
  'context-window': ContextWindowDiagram,
  'semantic-ranking': RankingDiagram,
  subagents: SubagentsDiagram,
};

export const diagramNames = Object.keys(diagrams);

export function DocsDiagram({ name, caption }: { name: string; caption: string }) {
  const Diagram = diagrams[name];

  return Diagram ? <Diagram caption={caption} /> : null;
}
