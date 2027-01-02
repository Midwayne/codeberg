import type { ChatStatus, UIMessage } from 'ai';

import { useElapsedSeconds } from '@/shared/hooks/use-elapsed';
import { useSteadyValue } from '@/shared/hooks/use-steady-value';
import { loaderForTurn, WorkingLoader } from './working-loader';
import { formatElapsed, turnCount, workingPhase } from './working-phase';

import './working-status.css';

/* The waiting label changes every few seconds so long turns still feel alive. */
const LABEL_SECONDS = 4;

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

  const latest = workingPhase(messages, Math.floor(seconds / LABEL_SECONDS));
  const phase = useSteadyValue(latest, `${latest.kind}:${latest.label}`, LABEL_HOLD_MS);

  const elapsed = formatElapsed(seconds);
  const label = `${phase.label}…`;

  return (
    <div role="status" aria-live="polite" aria-atomic="true" className="working-status text-sm text-foreground">
      <span className="sr-only">Working…</span>
      <WorkingLoader variant={loaderForTurn(turnCount(messages))} />
      <span aria-hidden="true" className="working-label" data-phase={phase.kind} key={phase.label}>
        <span className="working-label-text">{label}</span>
        <span className="working-shine"><span className="working-shine-text">{label}</span></span>
      </span>
      {elapsed && <span aria-hidden="true" className="working-elapsed">{elapsed}</span>}
    </div>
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
