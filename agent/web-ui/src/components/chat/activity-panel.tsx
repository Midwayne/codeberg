import type { UIMessage } from 'ai';
import { X } from 'lucide-react';
import { useEffect, useRef, type RefObject } from 'react';

import { activitySummary, isToolPart } from './activity-chip';
import { useActivitySelection } from './activity-selection';
import { Part, isActivityPart } from './message-body';
import { ToolViewRouter } from './tool-views';
import { useRetainedScroll } from './use-retained-scroll';
import { markerId, userPromptText } from '../../lib/message-rail';
import { isScheduledFollowUp } from '@agent/core/schedules/messages';
import type { AnyPart, ToolView } from './message';

/** `hidden` keeps the panel mounted under a source opened from it, so expanded rows and scroll survive. */
type ActivityPanelProps = { messages: UIMessage[]; hidden?: boolean };

/** The selected reply's tool calls, subagent runs, and reasoning, beside the transcript instead of inside it. */
export function ActivityPanel({ messages, hidden = false }: ActivityPanelProps) {
  const { panelId, openKey, close } = useActivitySelection();
  const closeRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLOListElement>(null);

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
      className="activity-panel absolute inset-y-0 right-0 z-40 flex w-[min(26rem,100%)] flex-col border-l border-border bg-background shadow-xl lg:static lg:z-auto lg:shadow-none"
    >
      <ActivityPanelHeader title={title} running={running} prompt={selected.prompt} closeRef={closeRef} onClose={close} />

      <ol ref={listRef} className="min-h-0 flex-1 space-y-1 overflow-y-auto px-3 py-2">
        {parts.map((part, index) => (
          <li key={partKey(part, index)} className="min-w-0">
            <ActivityStep part={part} />
          </li>
        ))}
      </ol>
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
    <header className="flex shrink-0 items-start gap-2 border-b border-border px-4 py-3">
      <div className="min-w-0 flex-1">
        <h2 className="text-sm font-medium text-foreground">Activity</h2>
        <p className="truncate text-xs text-muted-foreground">
          {title}
          {running ? ' · Running…' : ''}
        </p>
        {prompt && <p className="mt-1 line-clamp-2 text-xs text-muted-foreground/80">“{prompt}”</p>}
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

function ActivityStep({ part }: { part: AnyPart }) {
  return isToolPart(part) ? <ToolViewRouter part={part as ToolView} /> : <Part part={part} />;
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
