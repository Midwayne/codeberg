import { FileCode } from 'lucide-react';
import { useState } from 'react';
import { Response } from '@/features/chat/messages/response';

import { Collapsible, CopyButton } from '@/shared/ui/ui';
import type { HybridHit } from './evidence-extract';
import { formatLineRange } from './search-hit';
import { langFromPath } from '@/shared/utils/utils';

import type { HitListProps, SourceCardProps } from './tool-views';

export type DisplayHit = HybridHit;

/** Hits rendered at once; a long result grows a page at a time so it stays quick and its height stays put. */
export const HIT_PAGE = 25;

export function HitList({ icon, title, hits }: HitListProps) {
  const [shown, setShown] = useState(HIT_PAGE);

  const left = hits.length - shown;
  const next = Math.min(HIT_PAGE, left);

  return (
    <Collapsible icon={icon} title={title}>
      <div className="grid gap-2">
        {hits.slice(0, shown).map((hit, i) => (
          <SourceCard key={`${hit.repo ?? ''}:${hit.path}:${hit.start_line}:${i}`} hit={hit} />
        ))}
      </div>

      {left > 0 && (
        <button
          type="button"
          onClick={() => setShown((count) => count + HIT_PAGE)}
          className="mt-2 rounded-md px-2 py-1 text-xs text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
        >
          Show {next} more ({left} left)
        </button>
      )}
    </Collapsible>
  );
}

function SourceCard({ hit }: SourceCardProps) {
  const path = hit.path;
  const lang = langFromPath(path);
  const lines = formatLineRange(hit);
  return (
    <div className="source-card overflow-hidden rounded-lg border border-border bg-card">
      <div className="source-card-head flex items-center gap-2 border-b border-border px-3 py-1.5 text-xs">
        <FileCode className="size-3.5 shrink-0 text-muted-foreground" />
        {hit.repo && (
          <span className="shrink-0 rounded-xs bg-muted px-1.5 py-0.5 font-mono text-muted-foreground">{hit.repo}</span>
        )}
        <span className="truncate font-mono text-foreground" title={path}>
          {path}
        </span>
        {lines && (
          <span className="shrink-0 rounded-xs bg-muted px-1.5 py-0.5 font-mono text-muted-foreground">:{lines}</span>
        )}
        {hit.score != null && <span className="shrink-0 text-muted-foreground">{hit.score.toFixed(3)}</span>}
        {hit.grep_boost != null && hit.grep_boost > 0 && (
          <span className="shrink-0 text-muted-foreground">+{hit.grep_boost} lex</span>
        )}
        <CopyButton text={lines ? `${path}:${lines}` : path} className="ml-auto shrink-0" label="Copy path" />
      </div>
      {hit.symbol && <div className="px-3 pt-2 font-mono text-xs text-muted-foreground">{hit.symbol}</div>}
      {hit.snippet && (
        <div className="px-3 py-2">
          <Response className="text-sm">{`\`\`\`${lang}\n${hit.snippet}\n\`\`\``}</Response>
        </div>
      )}
    </div>
  );
}
