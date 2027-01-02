import { useRef, useState } from 'react';
import { RotateCcw } from 'lucide-react';
import type { DocStep } from '@/docs/blocks';
import { DocsMarkdown } from '@/docs/markdown';
import { PlayToggle, useAutoplay, useInterval } from './motion';

type FlowProps = { title: string; steps: DocStep[]; loop?: number };

export function nextStep(active: number, count: number, loop?: number): number {
  if (active + 1 < count) return active + 1;

  return loop ? loop - 1 : 0;
}

/** A step-through process: it plays on its own, and any step can be opened directly. */
export function DocsFlow({ title, steps, loop }: FlowProps) {
  const figure = useRef<HTMLElement>(null);
  const motion = useAutoplay(figure);
  const [active, setActive] = useState(0);
  const current = steps[active] ?? steps[0]!;

  useInterval(() => setActive((step) => nextStep(step, steps.length, loop)), 2600, motion.running);

  function select(index: number) {
    setActive(index);
    motion.setPlaying(false);
  }

  return (
    <figure ref={figure} aria-label={title} className="docs-figure docs-flow">
      <FigureHead title={title} playing={motion.playing} onPlaying={motion.setPlaying} />
      <ol className="docs-flow-steps">
        {steps.map((step, index) => (
          <li key={step.title} data-state={stepState(index, active)}>
            <button type="button" aria-pressed={index === active} onClick={() => select(index)}>
              <span className="docs-flow-index">{index + 1}</span>
              <span className="docs-flow-title">{step.title}</span>
            </button>
          </li>
        ))}
      </ol>
      {loop && (
        <p className="docs-flow-loop" data-returning={active === loop - 1 || undefined}>
          <RotateCcw aria-hidden="true" className="size-3.5" />Then back to step {loop}: {steps[loop - 1]!.title}
        </p>
      )}
      <div key={active} className="docs-flow-detail">
        <DocsMarkdown>{`**${current.title}.** ${current.text}`}</DocsMarkdown>
      </div>
    </figure>
  );
}

export function FigureHead({ title, playing, onPlaying }: { title: string; playing: boolean; onPlaying: (playing: boolean) => void }) {
  return (
    <div className="docs-figure-head">
      <span className="docs-figure-title">{title}</span>
      <PlayToggle playing={playing} onChange={onPlaying} />
    </div>
  );
}

function stepState(index: number, active: number) {
  if (index === active) return 'active';

  return index < active ? 'done' : undefined;
}
