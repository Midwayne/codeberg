import type { UseChatHelpers } from '@ai-sdk/react';
import type { UIMessage } from 'ai';
import type { RefObject } from 'react';

import type { CatalogModel, ChatModels, ModelSelection } from '@/features/models/models';
import type { ChatModelChoice } from '@/features/sessions/chat-model';
import type { TurnQueue } from '@/features/sessions/turn-queue';

import type { useMessagePins } from './rail/use-message-pins';
import type { useTurnQueue } from './composer/use-turn-queue';

export type ChatJump = { messageId: string; nonce: number };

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
  jump?: ChatJump;
  draftStore?: { text: string };
  /** Marks where a chat branched during this page session. */
  branch?: { parentTitle: string; messageCount: number };
};

export type ChatScrollOptions = {
  jump?: ChatJump;
  messages: UIMessage[];
  status: UseChatHelpers<UIMessage>['status'];
};

export type ChatViewState = {
  scrollRef: RefObject<HTMLDivElement | null>;
  messages: UIMessage[];
  hasCanvas: boolean;
  setDraft: (text: string) => void;
  promptRef: RefObject<HTMLTextAreaElement | null>;
  sessionId: string;
  learningEnabled: boolean;
  busy: boolean;
  ready: boolean;
  regenerate: () => void | Promise<void>;
  onBranch?: (throughIndex: number) => void;
  branch?: { parentTitle: string; messageCount: number };
  status: UseChatHelpers<UIMessage>['status'];
  error: Error | undefined;
  holdScroll: () => void;
  draft: string;
  chatModels?: ChatModels;
  ownModel: ModelSelection | null;
  modelError: string;
  onModelChange?: (model: ModelSelection | null) => Promise<void>;
  fileInputs: CatalogModel['inputs'];
  chatInputs: CatalogModel['inputs'];
  queue: ReturnType<typeof useTurnQueue>;
  pins: ReturnType<typeof useMessagePins>;
};
