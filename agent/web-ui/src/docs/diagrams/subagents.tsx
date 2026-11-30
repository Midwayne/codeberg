import { useRef, useState } from 'react';
import { Bot, CheckCircle2 } from 'lucide-react';
import { FigureHead } from './flow';
import { useAutoplay, useInterval } from './motion';

const tasks = [
  { brief: 'checkout · health', start: 0, length: 26 },
  { brief: 'billing · error rate', start: 3, length: 40 },
  { brief: 'search · last hour of logs', start: 6, length: 32 },
];

const finished = Math.max(...tasks.map((task) => task.start + task.length));
const cycle = finished + 22;

type Status = 'Queued' | 'Running' | 'Done';

export function taskProgress(task: (typeof tasks)[number], tick: number): { share: number; status: Status } {
  const share = Math.min(1, Math.max(0, (tick - task.start) / task.length));
  const status = share === 0 ? 'Queued' : share < 1 ? 'Running' : 'Done';

  return { share, status };
}

/** The chat agent fans independent checks out, then reviews the short reports. */
export function SubagentsDiagram({ caption }: { caption: string }) {
  const figure = useRef<HTMLElement>(null);
  const motion = useAutoplay(figure);
  const [tick, setTick] = useState(cycle - 1);
  const answering = tick >= finished;

  useInterval(() => setTick((value) => (value + 1) % cycle), 110, motion.running);

  return (
    <figure ref={figure} aria-label="Subagents run checks in parallel" className="docs-figure docs-agents">
      <FigureHead title="run_subagents" playing={motion.playing} onPlaying={motion.setPlaying} />
      <div className="docs-agents-grid">
        <div className="docs-agents-node" data-active={!answering || undefined}>
          <Bot aria-hidden="true" className="size-4" />Chat agent splits the request
        </div>
        <ul className="docs-agents-tasks">
          {tasks.map((task) => <TaskRow key={task.brief} brief={task.brief} {...taskProgress(task, tick)} />)}
        </ul>
        <div className="docs-agents-node" data-active={answering || undefined}>
          <CheckCircle2 aria-hidden="true" className="size-4" />Checks reports, writes the answer
        </div>
      </div>
      {caption && <figcaption>{caption}</figcaption>}
    </figure>
  );
}

function TaskRow({ brief, share, status }: { brief: string; share: number; status: Status }) {
  return (
    <li data-status={status}>
      <span className="docs-agents-brief">{brief}</span>
      <span className="docs-agents-status">{status}</span>
      <span className="docs-agents-track" aria-hidden="true"><span style={{ width: `${share * 100}%` }} /></span>
    </li>
  );
}
