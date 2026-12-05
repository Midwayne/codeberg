import { Loader2, Wrench } from 'lucide-react';

import { Collapsible } from '../ui';
import { spilledToolTitle } from '../../lib/tool-output';
import { toolInputLabel } from '@agent/core/tool-label.js';
import type {
  SpilledOutputProps,
  ToolPendingProps,
  ToolErrorProps,
  GenericToolProps,
  JsonBlockProps,
} from './tool-views';

export function SpilledOutput({ name, output }: SpilledOutputProps) {
  return (
    <Collapsible icon={<Wrench className="size-3.5" />} title={spilledToolTitle(name, output)}>
      <pre className="max-h-80 overflow-auto whitespace-pre-wrap rounded-md bg-background p-2 font-mono text-xs text-foreground/80">
        {output}
      </pre>
    </Collapsible>
  );
}

export function ToolPending({ name, part }: ToolPendingProps) {
  const label = toolInputLabel(part.input);

  return (
    <div className="my-2 flex items-center gap-2 text-xs text-muted-foreground">
      <Loader2 aria-hidden className="size-3.5 shrink-0 animate-spin motion-reduce:animate-none" />
      <span>
        Running <span className="font-mono">{name}</span>
        {label ? ` — “${label}”` : ''}…
      </span>
    </div>
  );
}

export function ToolError({ name, message }: ToolErrorProps) {
  return (
    <div className="my-2 rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive">
      <span className="font-mono">{name}</span>: {message}
    </div>
  );
}

export function GenericTool({ part, name }: GenericToolProps) {
  return (
    <Collapsible icon={<Wrench className="size-3.5" />} title={<span className="font-mono">{name}</span>}>
      <div className="space-y-2">
        {part.input !== undefined && <JsonBlock label="input" value={part.input} />}
        {part.output !== undefined && <JsonBlock label="output" value={part.output} />}
      </div>
    </Collapsible>
  );
}

function JsonBlock({ label, value }: JsonBlockProps) {
  const text = typeof value === 'string' ? value : JSON.stringify(value, null, 2);
  return (
    <div>
      <div className="mb-1 text-[0.6875rem] uppercase tracking-wide text-muted-foreground">{label}</div>
      <pre className="max-h-96 overflow-auto rounded-md bg-background p-2 font-mono text-xs text-foreground/80">{text}</pre>
    </div>
  );
}
