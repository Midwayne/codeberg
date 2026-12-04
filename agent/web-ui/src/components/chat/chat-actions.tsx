import { ChevronRight, Ellipsis } from 'lucide-react';
import { useId, useState, type ReactNode } from 'react';

import { CanvasLink } from '../../canvas/chat-actions';
import { useCanvasSettings } from '../../canvas/use-settings';
import { loadChatActionsOpen, saveChatActionsOpen } from '../../lib/chat-actions-tray';
import type { ChatView } from './chat';
import { PinnedMessages } from './pinned-messages';
import { scrollToMessage } from './use-rail-navigation';

type ChatActionsProps = { state: Parameters<typeof ChatView>[0] };

/** True when the chat shows floating actions, so the transcript leaves room for them on narrow screens. */
export function hasChatActions(state: ChatActionsProps['state']): boolean {
  return state.hasCanvas || state.pins.pinnedMessages.length > 0;
}

/**
 * Buttons floating over the chat's top-right corner: pinned messages and, once there is a drawing,
 * the canvas. A toggle collapses them so they stop covering the transcript.
 */
export function ChatActions({ state }: ChatActionsProps) {
  const { enabled: canvasEnabled } = useCanvasSettings();
  const showCanvas = Boolean(state.sessionId) && state.hasCanvas && canvasEnabled !== false;
  const { pins } = state;

  if (!showCanvas && pins.pinnedMessages.length === 0 && !pins.error) return null;

  const jump = (messageId: string) => {
    const root = state.scrollRef.current;
    if (root) scrollToMessage(root, messageId, state.holdScroll);
  };

  return (
    <ChatActionsTray pinCount={pins.pinnedMessages.length} forceOpen={Boolean(pins.error)}>
      <PinnedMessages messages={pins.pinnedMessages} onJump={jump} onUnpin={pins.togglePin} error={pins.error} />

      {showCanvas && <CanvasLink sessionId={state.sessionId} />}
    </ChatActionsTray>
  );
}

type ChatActionsTrayProps = {
  pinCount: number;
  /** Keeps the actions shown, e.g. while a pin error needs to be read. */
  forceOpen: boolean;
  /** Starts collapsed or shown regardless of the saved choice; for tests and previews. */
  defaultOpen?: boolean;
  children: ReactNode;
};

/** The actions slide out from a toggle; the choice is remembered in this browser. */
export function ChatActionsTray({ pinCount, forceOpen, defaultOpen, children }: ChatActionsTrayProps) {
  const [chosen, setChosen] = useState(() => defaultOpen ?? loadChatActionsOpen());
  const open = chosen || forceOpen;
  const trayId = useId();

  const toggle = () => {
    saveChatActionsOpen(!open);
    setChosen(!open);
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
          <span aria-hidden="true" className="absolute -right-1.5 -top-1.5 min-w-4 rounded-full bg-foreground px-1 text-[10px] leading-4 font-medium text-background">
            {pinCount}
          </span>
        )}
      </button>
    </nav>
  );
}
