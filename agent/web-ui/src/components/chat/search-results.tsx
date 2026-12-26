import { type ComponentRenderProps } from '@json-render/react';
import { ChevronRight, FileCode2, Search } from 'lucide-react';
import { z } from 'zod';

const match = z.strictObject({
  path: z.string(),
  symbol: z.string(),
  score: z.number().min(0).max(1),
  snippet: z.string(),
  start_line: z.number().int().positive().optional(),
  end_line: z.number().int().positive().optional(),
});

export const results = z.strictObject({ matches: z.array(match).max(50) });

function Match({ item }: { item: z.infer<typeof match> }) {
  const score = Math.round(item.score * 100);

  return (
    <details className="group border-t">
      <summary className="flex cursor-pointer items-center gap-3 px-4 py-3 hover:bg-muted/50">
        <FileCode2 className="size-4 shrink-0 text-muted-foreground" />
        <span className="min-w-0 flex-1 font-mono">
          <span className="block truncate text-sm font-medium">{item.symbol}</span>
          <span className="block truncate text-xs text-muted-foreground" title={item.path}>
            {item.path}{item.start_line && ':' + item.start_line}{item.end_line && '–' + item.end_line}
          </span>
        </span>
        <span className="hidden h-1.5 w-20 overflow-hidden rounded-full bg-muted sm:block">
          <span className="block h-full bg-emerald-500" style={{ width: score + '%' }} />
        </span>
        <span className="text-xs tabular-nums">{score}%</span>
        <ChevronRight className="size-4 text-muted-foreground group-open:rotate-90" />
      </summary>
      <pre className="overflow-auto bg-muted p-4 text-xs">{item.snippet}</pre>
    </details>
  );
}

export function SearchResults({ element }: ComponentRenderProps<z.infer<typeof results>>) {
  const { matches } = element.props;

  return (
    <section className="my-4 overflow-hidden rounded-xl border bg-background">
      <header className="flex items-center gap-2 bg-muted/50 px-4 py-3 text-sm font-medium">
        <Search className="size-4" />
        Search results ({matches.length})
        <span className="ml-auto text-xs text-muted-foreground">Relevance</span>
      </header>
      {matches.map((item, index) => <Match key={index} item={item} />)}
    </section>
  );
}
