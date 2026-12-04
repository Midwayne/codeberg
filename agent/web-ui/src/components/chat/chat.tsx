import { ChatError } from './chat-error';
import { ChatCanvasActions } from '../../canvas/chat-actions';
import { canvasAnchor } from '../../canvas/conversation';
import { useChatScroll } from './use-chat-scroll';
import { useProjectApi } from '../../lib/project-api';
import type { UseChatHelpers } from '@ai-sdk/react';
import type { UIMessage } from 'ai';
import { useCallback, useMemo, useRef, useState } from 'react';
import type { TurnQueue } from '../../sessions/turn-queue';
import { useTurnQueue } from './use-turn-queue';
import { WorkingStatus } from './working-status';

import { ChatActivityLayout } from './chat-activity-layout';
import { MessageList } from './message-list';
import { MessageRail } from './message-rail';
import { ChatComposer } from './chat-composer';
import { PinnedMessages } from './pinned-messages';
import { useMessagePins } from './use-message-pins';
import { scrollToMessage } from './use-rail-navigation';
import { ChatEmptyState } from './chat-empty';

import { chatModelEntry, type ChatModels, type ModelSelection } from '../../lib/models';
import type { ChatModelChoice } from '../../sessions/chat-model';
import { useChatModel } from './use-chat-model';
import { historyInputs } from '../../lib/prompt-files';
import { useSceneEvents } from './use-scene-events';

// Each retained workspace view subscribes to its own session with `useChat`.
// `Chat` presents those helpers. Branching is a session
// operation: this component only reports the message index to branch through.
export type ChatProps = {
  chat: UseChatHelpers<UIMessage>;
  turns?: TurnQueue;
  onBranch?: (throughIndex: number) => void;
  sessionId: string;
  learningEnabled: boolean;
  /** The catalog and default; absent until loaded. */
  chatModels?: ChatModels;
  /** This chat's own model choice; without it the chat follows the default. */
  model?: ChatModelChoice;
  onModelChange?: (model: ModelSelection | null) => Promise<void>;
  jump?: { messageId: string; nonce: number };
  draftStore?: { text: string };
  /** Marks where a chat branched during this page session. */
  branch?: { parentTitle: string; messageCount: number };
};

export function Chat(props: ChatProps) {
  const state = useChatView(props);

  return <ChatView {...state} />;
}

type ChatViewOptions = ChatProps;

export function useChatView({ chat, turns, onBranch, sessionId, learningEnabled, chatModels, model, onModelChange, jump, draftStore, branch }: ChatViewOptions) {
  const { ready } = useProjectApi();
  const { messages, status, error } = chat;
  const queue = useTurnQueue(turns, chat);
  const busy = status === 'submitted' || status === 'streaming' || queue.snapshot.steering;
  const [draft, updateDraft] = useState(draftStore?.text ?? '');

  const setDraft = (text: string) => {
    if (draftStore) draftStore.text = text;

    updateDraft(text);
  };

  const promptRef = useRef<HTMLTextAreaElement>(null);
  const { scrollRef, holdScroll } = useChatScroll({ jump, messages, status });
  useSceneEvents(status);
  const hasCanvas = useMemo(() => Boolean(canvasAnchor(messages)), [messages]);
  const { ownModel, modelError } = useChatModel(model);
  const fileInputs = useMemo(() => historyInputs(messages), [messages]);
  const pins = useMessagePins(sessionId, messages);

  return {
    scrollRef,
    messages,
    hasCanvas,
    setDraft,
    promptRef,
    sessionId,
    learningEnabled,
    busy,
    ready,
    regenerate: queue.regenerate,
    onBranch,
    branch,
    status,
    error,
    holdScroll,
    draft,
    chatModels,
    ownModel,
    modelError,
    onModelChange,
    fileInputs,
    chatInputs: chatModelEntry(chatModels, ownModel)?.inputs ?? ['text'],
    queue,
    pins,
  };
}

type ChatViewProps = ReturnType<typeof useChatView>;

export function ChatView(state: ChatViewProps) {
  const { ready, regenerate } = state;
  const empty = state.messages.length === 0;
  const onRegenerate = useCallback(() => {
    if (ready) void regenerate();
  }, [ready, regenerate]);

  return (
    <ChatActivityLayout messages={state.messages}>
      <ChatPinnedBar state={state} />
      <div className="relative flex min-h-0 flex-1 flex-col">
        <ChatCanvasActions messages={state.messages} sessionId={state.sessionId} />
        <div ref={state.scrollRef} className="min-h-0 flex-1 overflow-y-auto [scrollbar-gutter:stable]">
          <div className={`mx-auto flex max-w-4xl flex-col gap-6 px-4 sm:px-8 ${contentSpacing(state.hasCanvas, empty)}`}>
            {empty && <ChatEmptyState />}

            <MessageList
              messages={state.messages}
              sessionId={state.sessionId}
              learningEnabled={state.learningEnabled}
              busy={state.busy}
              onRegenerate={onRegenerate}
              onBranch={state.onBranch}
              branch={state.branch}
              pinnedIds={state.pins.pinnedIds}
              onTogglePin={state.pins.togglePin}
            />

            <WorkingStatus status={state.status} messages={state.messages} steering={state.queue.snapshot.steering} />

            <ChatError state={state} />
          </div>
        </div>
        <ChatNavigation state={state} />
      </div>

      <ChatComposer state={state} />

      {/* Equal space below the composer centers a new chat's greeting and composer. */}
      {empty && <div aria-hidden="true" className="hidden flex-1 sm:block" />}
    </ChatActivityLayout>
  );
}

function contentSpacing(hasCanvas: boolean, empty: boolean): string {
  if (empty) return `min-h-full justify-center pb-6 sm:justify-end sm:pb-4 ${hasCanvas ? 'pt-16 lg:pt-6' : 'pt-6'}`;

  return hasCanvas ? 'pt-16 pb-6 lg:pt-6' : 'py-6';
}

type ChatPinnedBarProps = { state: Parameters<typeof ChatView>[0] };

function ChatPinnedBar({ state }: ChatPinnedBarProps) {
  const jump = (messageId: string) => {
    const root = state.scrollRef.current;
    if (root) scrollToMessage(root, messageId, state.holdScroll);
  };

  return (
    <PinnedMessages
      messages={state.pins.pinnedMessages}
      onJump={jump}
      onUnpin={state.pins.togglePin}
      error={state.pins.error}
    />
  );
}

type ChatNavigationProps = { state: Parameters<typeof ChatView>[0] };

function ChatNavigation({ state }: ChatNavigationProps) {
  return (
    <MessageRail
      scrollRef={state.scrollRef}
      messages={state.messages}
      onNavigate={state.holdScroll}
    />
  );
}
