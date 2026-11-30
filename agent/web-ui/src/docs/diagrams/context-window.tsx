import { useId, useMemo, useRef, useState } from 'react';
import { contextTimeline, contextTotal, contextTurns, type ContextState } from './context-model';
import { FigureHead } from './flow';
import { useAutoplay, useInterval } from './motion';

const segments = [
  { key: 'instructions', label: 'Instructions' },
  { key: 'summary', label: 'Summary' },
  { key: 'history', label: 'Messages' },
  { key: 'notes', label: 'Cleared-result notes' },
  { key: 'results', label: 'Tool results' },
] as const;

const events = {
  grow: 'Messages and tool results pile up turn by turn.',
  clear: 'Past half the ceiling, earlier tool results become short notes that point at saved files.',
  summarize: 'Near the ceiling, older messages condense into one summary. Recent messages and this request stay whole.',
};

/** Scrub or play a chat's life to watch clearing and summaries keep it inside the ceiling. */
export function ContextWindowDiagram({ caption }: { caption: string }) {
  const id = useId();
  const figure = useRef<HTMLElement>(null);
  const motion = useAutoplay(figure);
  const timeline = useMemo(() => contextTimeline(), []);
  const [turn, setTurn] = useState(1);
  const state = timeline[turn - 1]!;

  useInterval(() => setTurn((value) => (value % contextTurns) + 1), 450, motion.running);

  return (
    <figure ref={figure} aria-label="How chat context stays bounded" className="docs-figure docs-context">
      <FigureHead title="Inside the context window" playing={motion.playing} onPlaying={motion.setPlaying} />
      <ContextBar state={state} />
      <Sparkline timeline={timeline} turn={turn} />
      <label htmlFor={`${id}-turn`} className="docs-context-slider">
        <span>Turn <strong>{turn}</strong> of {contextTurns}</span>
        <input id={`${id}-turn`} type="range" min={1} max={contextTurns} value={turn}
          onChange={(event) => {
            motion.setPlaying(false);
            setTurn(Number(event.target.value));
          }} />
      </label>
      <p className="docs-context-event" data-event={state.event}>{events[state.event]}</p>
      {caption && <figcaption>{caption}</figcaption>}
    </figure>
  );
}

function ContextBar({ state }: { state: ContextState }) {
  return (
    <div>
      <div className="docs-context-bar-wrap">
        <div className="docs-context-bar" role="img" aria-label={`${Math.round(contextTotal(state))}% of the working ceiling in use`}>
          {segments.map(({ key }) => <span key={key} data-segment={key} style={{ width: `${state[key]}%` }} />)}
        </div>
        <span className="docs-context-mark" style={{ left: '50%' }}>Clear<span className="docs-mark-long"> older results</span></span>
        <span className="docs-context-mark" style={{ left: '85%' }}>Summarize</span>
      </div>
      <ul className="docs-context-legend">
        {segments.map(({ key, label }) => <li key={key} data-segment={key}>{label}</li>)}
      </ul>
    </div>
  );
}

/** Total use per turn: the sawtooth shows the ceiling is never reached. */
function Sparkline({ timeline, turn }: { timeline: ContextState[]; turn: number }) {
  const x = (index: number) => (index / (timeline.length - 1)) * 300;
  const y = (percent: number) => 60 - (percent / 100) * 56;
  const points = timeline.map((state, index) => `${x(index).toFixed(1)},${y(contextTotal(state)).toFixed(1)}`).join(' ');
  const cursor = timeline[turn - 1]!;

  return (
    <svg viewBox="0 0 300 62" preserveAspectRatio="none" aria-hidden="true" className="docs-context-spark">
      <line x1="0" x2="300" y1={y(100)} y2={y(100)} className="docs-spark-ceiling" />
      <line x1="0" x2="300" y1={y(50)} y2={y(50)} className="docs-spark-half" />
      <polyline points={points} className="docs-spark-line" />
      <line x1={x(turn - 1)} x2={x(turn - 1)} y1="0" y2="62" className="docs-spark-cursor" />
      <circle cx={x(turn - 1)} cy={y(contextTotal(cursor))} r="3" className="docs-spark-dot" />
    </svg>
  );
}
