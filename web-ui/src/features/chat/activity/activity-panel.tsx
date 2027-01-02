import type { UIMessage } from 'ai';
import { X } from 'lucide-react';
import { useEffect, useRef, type CSSProperties, type RefObject } from 'react';

import { activitySummary, isRunning, isToolPart } from './activity-chip';
import { useActivitySelection } from './activity-selection';
import { Part, isActivityPart } from '@/features/chat/messages/message-body';
import { ToolViewRouter } from '@/features/chat/tools/tool-views';
import { useRetainedScroll } from '@/features/chat/use-retained-scroll';
import { ResizeHandle, usePanelWidth } from '@/shared/ui/resize-handle';
import { markerId, userPromptText } from '@/features/chat/rail/rail-model';
import { isScheduledFollowUp } from '@/features/schedules/messages';
import type { AnyPart, ToolView } from '@/features/chat/messages/message';

import './activity-panel.css';

/** `hidden` keeps the panel mounted under a source opened from it, so expanded rows and scroll survive. */
type ActivityPanelProps = { messages: UIMessage[]; hidden?: boolean };

/** The selected reply's tool calls, subagent runs, and reasoning, beside the transcript instead of inside it. */
export function ActivityPanel({ messages, hidden = false }: ActivityPanelProps) {
  const { panelId, openKey, close } = useActivitySelection();
  const closeRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLOListElement>(null);
  const resize = usePanelWidth('activity');

  const selected = openKey ? selectedReply(messages, openKey) : undefined;

  useOpenFocus(openKey, closeRef);
  useRetainedScroll(listRef, !hidden);

  // A regenerated or branched-away reply leaves nothing to show; forget it so a later reply cannot reopen it.
  const stale = Boolean(openKey && !selected);

  useEffect(() => {
    if (stale) close({ restoreFocus: false });
  }, [stale, close]);

  if (!selected) return null;

  const parts = selected.message.parts.filter(isActivityPart);
  const { title, running } = activitySummary(parts);

  return (
    <aside
      id={panelId}
      aria-label="Activity"
      hidden={hidden}
      inert={hidden}
      onKeyDown={(event) => event.key === 'Escape' && close()}
      style={resize.style}
      className="activity-panel absolute inset-y-0 right-0 z-40 flex w-[min(26rem,100%)] flex-col border-l border-border bg-background shadow-xl lg:relative lg:z-auto lg:w-[var(--panel-width)] lg:max-w-[50vw] lg:shrink-0 lg:shadow-none"
    >
      <ResizeHandle {...resize.handle} label="Resize activity panel" from="lg" />

      <ActivityPanelHeader title={title} running={running} prompt={selected.prompt} closeRef={closeRef} onClose={close} />

      <ActivitySteps parts={parts} listRef={listRef} />
    </aside>
  );
}

type HeaderProps = {
  title: string;
  running: boolean;
  prompt: string;
  closeRef: RefObject<HTMLButtonElement | null>;
  onClose: () => void;
};

function ActivityPanelHeader({ title, running, prompt, closeRef, onClose }: HeaderProps) {
  return (
    <header className="activity-header" data-running={running || undefined}>
      <div className="min-w-0 flex-1">
        <h2 className="activity-title">Activity</h2>
        <p className="activity-summary">
          <span className="activity-live" aria-hidden="true" />
          <span className="truncate">{title}{running ? ' · Running…' : ''}</span>
        </p>
        {prompt && <p className="activity-prompt">“{prompt}”</p>}
      </div>

      <button
        ref={closeRef}
        type="button"
        aria-label="Close activity"
        onClick={() => onClose()}
        className="inline-flex size-8 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
      >
        <X aria-hidden className="size-4" />
      </button>
    </header>
  );
}

/*
 * Focus moves into the panel only when the user picks a different reply. Showing a
 * retained chat again re-runs its effects, and that must not pull focus off the composer.
 */
function useOpenFocus(openKey: string | null, closeRef: RefObject<HTMLButtonElement | null>) {
  const focusedKey = useRef<string | null>(null);

  useEffect(() => {
    if (openKey === focusedKey.current) return;

    focusedKey.current = openKey;

    if (openKey) closeRef.current?.focus({ preventScroll: true });
  }, [openKey, closeRef]);
}

/** The steps on a rail, each with a dot for its status; they stagger in as the panel opens. */
function ActivitySteps({ parts, listRef }: { parts: AnyPart[]; listRef: RefObject<HTMLOListElement | null> }) {
  return (
    <ol ref={listRef} className="activity-steps min-h-0 flex-1 overflow-y-auto">
      {parts.map((part, index) => (
        <li
          key={partKey(part, index)}
          className="activity-step"
          data-status={stepStatus(part)}
          style={{ '--step': Math.min(index, 12) } as CSSProperties}
        >
          <span className="activity-step-dot" aria-hidden="true" />
          <div className="min-w-0 flex-1">
            <ActivityStep part={part} />
          </div>
        </li>
      ))}
    </ol>
  );
}

function ActivityStep({ part }: { part: AnyPart }) {
  return isToolPart(part) ? <ToolViewRouter part={part as ToolView} /> : <Part part={part} />;
}

/** Drives the step's dot on the timeline. */
function stepStatus(part: AnyPart): 'thought' | 'running' | 'error' | 'done' {
  if (!isToolPart(part)) return 'thought';

  const tool = part as ToolView;
  if (tool.state === 'output-error') return 'error';

  return isRunning(tool) ? 'running' : 'done';
}

function partKey(part: AnyPart, index: number): string {
  return 'toolCallId' in part ? `tool:${String(part.toolCallId)}` : `part:${index}`;
}

type SelectedReply = { message: UIMessage; prompt: string };

/* The reply whose rail id matches, with the question that started it for context. */
function selectedReply(messages: UIMessage[], key: string): SelectedReply | undefined {
  const index = messages.findIndex((message, position) => markerId(message, position) === key);
  if (index < 0) return undefined;

  // Scheduled follow-ups are stored as user turns, but nobody asked them.
  const question = messages.slice(0, index).reverse().find((message) => message.role === 'user' && !isScheduledFollowUp(message));

  return { message: messages[index]!, prompt: question ? userPromptText(question).trim() : '' };
}
