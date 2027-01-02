import { ChatError } from './chat-error';
import { canvasAnchor } from '@/features/canvas/conversation';
import { useChatScroll } from './use-chat-scroll';
import { useProjectApi } from '@/features/projects/project-api';
import type { UseChatHelpers } from '@ai-sdk/react';
import type { UIMessage } from 'ai';
import { useCallback, useMemo, useRef, useState } from 'react';
import type { TurnQueue } from '@/features/sessions/turn-queue';
import { useTurnQueue } from '@/features/chat/composer/use-turn-queue';
import { WorkingStatus } from '@/features/chat/loader/working-status';

import { ChatActivityLayout } from '@/features/chat/activity/chat-activity-layout';
import { MessageList } from '@/features/chat/messages/message-list';
import { MessageRail } from '@/features/chat/rail/message-rail';
import { ChatComposer } from '@/features/chat/composer/chat-composer';
import { ChatActions, useChatActionsVisibility } from './chat-actions';
import { useMessagePins } from '@/features/chat/rail/use-message-pins';
import { ChatEmptyState } from './chat-empty';

import { chatModelEntry, type ChatModels, type ModelSelection } from '@/features/models/models';
import type { ChatModelChoice } from '@/features/sessions/chat-model';
import { useChatModel } from './use-chat-model';
import { historyInputs } from '@/features/chat/composer/prompt-file-utils';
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
  const actions = useChatActionsVisibility(state);
  const onRegenerate = useCallback(() => {
    if (ready) void regenerate();
  }, [ready, regenerate]);

  return (
    <ChatActivityLayout messages={state.messages}>
      <div className="relative flex min-h-0 flex-1 flex-col">
        <ChatActions state={state} visibility={actions} />
        <div ref={state.scrollRef} className="min-h-0 flex-1 overflow-y-auto [scrollbar-gutter:stable]">
          <div className={`mx-auto flex max-w-4xl flex-col gap-6 px-4 sm:px-8 ${contentSpacing(actions.visible, empty)}`}>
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

/** Floating chat actions get room above the transcript on narrow screens. */
function contentSpacing(hasActions: boolean, empty: boolean): string {
  if (empty) return `min-h-full justify-center pb-6 sm:justify-end sm:pb-4 ${hasActions ? 'pt-16 lg:pt-6' : 'pt-6'}`;

  return hasActions ? 'pt-16 pb-6 lg:pt-6' : 'py-6';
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
