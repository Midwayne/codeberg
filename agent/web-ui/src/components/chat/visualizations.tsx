import type { ComponentRenderProps } from '@json-render/react';
import { ArrowDown } from 'lucide-react';
import { z } from 'zod';

export const bars = z.object({
  title: z.string(),
  data: z.array(z.object({ label: z.string(), value: z.number().nonnegative() })).min(1).max(100),
});

export function BarChart({ element }: ComponentRenderProps<z.infer<typeof bars>>) {
  const { title, data } = element.props;
  const max = Math.max(...data.map(item => item.value)) || 1;

  return (
    <figure className="space-y-3 rounded-xl border p-4 text-sm">
      <figcaption className="font-medium">{title}</figcaption>
      {data.map(({ label, value }, index) => (
        <div key={index} className="grid grid-cols-[minmax(0,1fr)_2fr_auto] items-center gap-3">
          <span>{label}</span>
          <div className="h-2 overflow-hidden rounded-full bg-muted">
            <div className="h-full rounded-full bg-teal-500" style={{ width: value / max * 100 + '%' }} />
          </div>
          <span className="font-mono tabular-nums">{value}</span>
        </div>
      ))}
    </figure>
  );
}

export const flow = z.object({ steps: z.array(z.string()).min(1).max(50) });

export function Flow({ element }: ComponentRenderProps<z.infer<typeof flow>>) {
  return (
    <ol className="flex list-none flex-col items-center gap-2 text-sm">
      {element.props.steps.map((step, index) => (
        <li key={index} className="flex flex-col items-center gap-2">
          {index > 0 && <ArrowDown aria-hidden className="size-4 text-muted-foreground" />}
          <span className="rounded-lg border bg-muted/50 px-4 py-2">{step}</span>
        </li>
      ))}
    </ol>
  );
}
