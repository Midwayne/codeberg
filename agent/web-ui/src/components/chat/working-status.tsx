import type { ChatStatus, UIMessage } from 'ai';
import { Brain } from 'lucide-react';

import { useElapsedSeconds } from './use-elapsed';
import { useSteadyValue } from './use-steady-value';
import { loaderForTurn, WorkingLoader } from './working-loader';
import { formatElapsed, turnCount, workingPhase, type WorkingPhase } from './working-phase';

import './working-status.css';

/* Each label stays readable for at least this long, however fast tools finish. */
const LABEL_HOLD_MS = 1200;

type WorkingStatusProps = { status: ChatStatus; messages: UIMessage[]; steering?: boolean };
export function WorkingStatus({ status, messages, steering }: WorkingStatusProps) {
  if (!steering && status !== 'submitted' && status !== 'streaming') return null;
  if (!steering && status === 'streaming' && hasVisibleResponse(messages)) return null;

  return <WorkingIndicator messages={messages} />;
}

type WorkingIndicatorProps = { messages: UIMessage[] };

function WorkingIndicator({ messages }: WorkingIndicatorProps) {
  const seconds = useElapsedSeconds();

  const latest = workingPhase(messages);
  const phase = useSteadyValue(latest, phaseKey(latest), LABEL_HOLD_MS);

  const elapsed = formatElapsed(seconds);

  return (
    <div role="status" aria-live="polite" aria-atomic="true" className="working-status text-sm text-foreground"
      data-phase={phase.kind}>
      <span className="sr-only">Working…</span>
      {phase.kind === 'thinking'
        ? <ThinkingBrain />
        : <ToolLabel label={phase.label} turn={turnCount(messages)} />}
      {elapsed && <span aria-hidden="true" className="working-elapsed">{elapsed}</span>}
    </div>
  );
}

function phaseKey(phase: WorkingPhase): string {
  return phase.kind === 'tool' ? `tool:${phase.label}` : phase.kind;
}

/* While the model thinks, a tiny pulsing brain says so without words. */
function ThinkingBrain() {
  return <Brain aria-hidden="true" className="working-brain" size={16} strokeWidth={1.75} />;
}

/* A running tool is named, beside the turn's loader, so the user sees what the agent is doing. */
function ToolLabel({ label, turn }: { label: string; turn: number }) {
  const text = `${label}…`;

  return (
    <>
      <WorkingLoader variant={loaderForTurn(turn)} />
      <span aria-hidden="true" className="working-label" key={label}>
        <span className="working-label-text">{text}</span>
        <span className="working-shine"><span className="working-shine-text">{text}</span></span>
      </span>
    </>
  );
}

/*
 * Only text being written right now replaces the indicator. Earlier text does not:
 * after a finished tool, finished reasoning, or a new step the turn is still running.
 */
function hasVisibleResponse(messages: UIMessage[]): boolean {
  const latest = messages.at(-1);
  if (latest?.role !== 'assistant') return false;

  const part = latest.parts.at(-1);

  return part?.type === 'text' && Boolean(part.text.trim());
}
