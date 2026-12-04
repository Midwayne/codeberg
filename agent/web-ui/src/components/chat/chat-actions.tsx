import { CanvasLink } from '../../canvas/chat-actions';
import { useCanvasSettings } from '../../canvas/use-settings';
import type { ChatView } from './chat';
import { PinnedMessages } from './pinned-messages';
import { scrollToMessage } from './use-rail-navigation';

type ChatActionsProps = { state: Parameters<typeof ChatView>[0] };

/** True when the chat shows floating actions, so the transcript leaves room for them on narrow screens. */
export function hasChatActions(state: ChatActionsProps['state']): boolean {
  return state.hasCanvas || state.pins.pinnedMessages.length > 0;
}

/** Buttons floating over the chat's top-right corner: pinned messages and, once there is a drawing, the canvas. */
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
    <nav aria-label="Chat actions" className="absolute right-3 top-3 z-10 flex items-start gap-2 sm:right-14">
      <PinnedMessages messages={pins.pinnedMessages} onJump={jump} onUnpin={pins.togglePin} error={pins.error} />

      {showCanvas && <CanvasLink sessionId={state.sessionId} />}
    </nav>
  );
}
