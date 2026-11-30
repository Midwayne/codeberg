import { useRef, useState } from 'react';
import { FigureHead } from './flow';
import { useAutoplay, useInterval } from './motion';

type Mode = 'similarity' | 'combined';
type Row = { name: string; similarity: number; keyword: number };

const rows: Row[] = [
  { name: 'httpClient.send', similarity: 0.83, keyword: 0 },
  { name: 'scheduleRetry', similarity: 0.81, keyword: 0.5 },
  { name: 'retryWithBackoff', similarity: 0.78, keyword: 1 },
  { name: 'backoffPolicy', similarity: 0.74, keyword: 0.5 },
  { name: 'logRetry', similarity: 0.7, keyword: 0.5 },
];

export function rankScore(row: Row, mode: Mode): number {
  return mode === 'similarity' ? row.similarity : 0.7 * row.similarity + 0.3 * row.keyword;
}

export function rankRows(mode: Mode): Row[] {
  return [...rows].sort((a, b) => rankScore(b, mode) - rankScore(a, mode));
}

/** The same five chunks, reordered when exact query words count for 30%. */
export function RankingDiagram({ caption }: { caption: string }) {
  const figure = useRef<HTMLElement>(null);
  const motion = useAutoplay(figure);
  const [mode, setMode] = useState<Mode>('similarity');
  const order = rankRows(mode).map((row) => row.name);

  useInterval(() => setMode((value) => (value === 'similarity' ? 'combined' : 'similarity')), 3200, motion.running);

  function choose(next: Mode) {
    motion.setPlaying(false);
    setMode(next);
  }

  return (
    <figure ref={figure} aria-label="How semantic search ranks results" className="docs-figure docs-rank">
      <FigureHead title={'Query: "retry backoff"'} playing={motion.playing} onPlaying={motion.setPlaying} />
      <div role="radiogroup" aria-label="Ranking" className="docs-segmented">
        <ModeButton mode="similarity" current={mode} onChoose={choose}>Similarity only</ModeButton>
        <ModeButton mode="combined" current={mode} onChoose={choose}>+ Keyword match</ModeButton>
      </div>
      <ol className="docs-rank-list" style={{ height: `${rows.length * 3}rem` }}>
        {rows.map((row) => <RankRow key={row.name} row={row} rank={order.indexOf(row.name)} mode={mode} />)}
      </ol>
      {caption && <figcaption>{caption}</figcaption>}
    </figure>
  );
}

function ModeButton({ mode, current, onChoose, children }: { mode: Mode; current: Mode; onChoose: (mode: Mode) => void; children: string }) {
  return <button type="button" role="radio" aria-checked={mode === current} onClick={() => onChoose(mode)}>{children}</button>;
}

function RankRow({ row, rank, mode }: { row: Row; rank: number; mode: Mode }) {
  return (
    <li className="docs-rank-row" style={{ transform: `translateY(${rank * 3}rem)` }} data-top={rank === 0 || undefined}>
      <span className="docs-rank-pos">{rank + 1}</span>
      <code>{row.name}</code>
      <span className="docs-rank-bars" aria-hidden="true">
        <span data-kind="similarity" style={{ width: `${row.similarity * (mode === 'combined' ? 70 : 100)}%` }} />
        <span data-kind="keyword" style={{ width: mode === 'combined' ? `${row.keyword * 30}%` : '0%' }} />
      </span>
      <span className="docs-rank-score">{rankScore(row, mode).toFixed(2)}</span>
    </li>
  );
}
