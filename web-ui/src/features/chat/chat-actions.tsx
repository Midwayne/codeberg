import { ChevronRight, Ellipsis } from 'lucide-react';
import { useEffect, useId, useState, type ReactNode } from 'react';

import { CanvasLink } from '@/features/canvas/chat-actions';
import { useCanvasSettings } from '@/features/canvas/use-settings';
import { loadChatActionsOpen, saveChatActionsOpen } from './chat-actions-tray';
import type { ChatView } from './chat';
import { PinnedMessages } from '@/features/chat/rail/pinned-messages';
import { scrollToMessage } from '@/features/chat/rail/use-rail-navigation';

type ChatViewState = Parameters<typeof ChatView>[0];

/**
 * What the floating actions show. The transcript uses `visible` to leave room for them on
 * narrow screens, so the padding always matches the buttons actually drawn.
 */
export function useChatActionsVisibility(state: Pick<ChatViewState, 'sessionId' | 'hasCanvas' | 'pins'>) {
  const { enabled: canvasEnabled } = useCanvasSettings();
  const showCanvas = Boolean(state.sessionId) && state.hasCanvas && canvasEnabled !== false;
  const visible = showCanvas || state.pins.pinnedMessages.length > 0 || Boolean(state.pins.error);

  return { showCanvas, visible };
}

type ChatActionsProps = { state: ChatViewState; visibility: ReturnType<typeof useChatActionsVisibility> };

/**
 * Buttons floating over the chat's top-right corner: pinned messages and, once there is a drawing,
 * the canvas. A toggle collapses them so they stop covering the transcript.
 */
export function ChatActions({ state, visibility }: ChatActionsProps) {
  const { pins } = state;

  if (!visibility.visible) return null;

  const jump = (messageId: string) => {
    const root = state.scrollRef.current;
    if (root) scrollToMessage(root, messageId, state.holdScroll);
  };

  return (
    <ChatActionsTray pinCount={pins.pinnedMessages.length} revealId={pins.error?.id}>
      <PinnedMessages messages={pins.pinnedMessages} onJump={jump} onUnpin={state.busy ? undefined : pins.togglePin}
        error={pins.error?.message} onDismissError={pins.dismissError} />

      {visibility.showCanvas && <CanvasLink sessionId={state.sessionId} />}
    </ChatActionsTray>
  );
}

type ChatActionsTrayProps = {
  pinCount: number;
  /** Each new value shows the actions once, e.g. so a pin error can be read; hiding still works. */
  revealId?: number;
  /** Starts collapsed or shown regardless of the saved choice; for tests and previews. */
  defaultOpen?: boolean;
  children: ReactNode;
};

/** The actions slide out from a toggle; the choice is remembered in this browser. */
export function ChatActionsTray({ pinCount, revealId, defaultOpen, children }: ChatActionsTrayProps) {
  const [open, setOpen] = useState(() => defaultOpen ?? loadChatActionsOpen());
  const trayId = useId();

  // Shown for this page only: the saved choice stays as the user left it.
  useEffect(() => {
    if (revealId !== undefined) setOpen(true);
  }, [revealId]);

  const toggle = () => {
    saveChatActionsOpen(!open);
    setOpen(!open);
  };

  return (
    <nav aria-label="Chat actions" className="pointer-events-none absolute right-3 top-3 z-10 flex items-start gap-2 sm:right-14">
      <div id={trayId} inert={!open} data-open={open} className="chat-actions-tray flex items-start gap-2">
        {children}
      </div>

      <button type="button" onClick={toggle} aria-expanded={open} aria-controls={trayId}
        aria-label={open ? 'Hide chat actions' : 'Show chat actions'} title={open ? 'Hide chat actions' : 'Show chat actions'}
        className="pointer-events-auto relative mt-1.5 inline-flex size-8 items-center justify-center rounded-full border border-border bg-background text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring">
        {open ? <ChevronRight aria-hidden="true" className="size-4" /> : <Ellipsis aria-hidden="true" className="size-4" />}

        {!open && pinCount > 0 && (
          <span aria-hidden="true" className="absolute -right-1.5 -top-1.5 min-w-4 rounded-full bg-primary px-1 text-[0.6875rem] leading-4 font-medium text-primary-foreground">
            {pinCount}
          </span>
        )}
      </button>
    </nav>
  );
}
