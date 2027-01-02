import type { Chat } from '@ai-sdk/react';
import type { UIMessage } from 'ai';
import type { Dispatch, RefObject, SetStateAction } from 'react';

import type { ModelSelection } from '@/features/models/models';

import type { ChatModelChoice } from './chat-model';
import type { ChatSaveState } from './chat-save-state';
import type { SaveSessionInput } from './sessions';
import type { TurnQueue } from './turn-queue';

export type WorkspaceChatSave = SaveSessionInput;

export type ChatLoad =
  | { id: string; status: 'loading' }
  | { id: string; status: 'error'; message: string };

/** Where a chat forked, so its view can mark the copied part of the transcript. */
export interface ChatBranchOrigin {
  parentTitle: string;
  messageCount: number;
  /** Set once the arrival animation has played, so reopening the chat stays still. */
  announced?: boolean;
}

export interface WorkspaceChat {
  id: string;
  title?: string;
  parentId?: string;
  /** Present only on a chat branched during this page session. */
  branch?: ChatBranchOrigin;
  chat: Chat<UIMessage>;
  /** This chat's own model; the next message runs on it. */
  model: ChatModelChoice;
  /** Choose this chat's model, or `null` to follow the default, and save it with the chat. */
  setModel: (model: ModelSelection | null) => Promise<void>;
  turns: TurnQueue;
  persistence: ChatSaveState;
  /** Unsent text belongs to this tab's session, independently of retained DOM. */
  draft: { text: string };
  readonly disposed: boolean;
  readonly createdAt: number;
  dispose: () => Promise<void>;
  /** Write the current transcript through the same queue as turn saves. */
  save: () => Promise<void>;
  reload: (record: WorkspaceChatSave) => Promise<boolean>;
}

/** A chat's own model, and whether it came from a record the server already has. */
/** `serverRun`: a server run owns the saved messages, so sends need no browser save first. */
export type ChatOrigin = { model?: ModelSelection | null; saved?: boolean; serverRun?: boolean };

/** Opens a chat in the project registry; `model` restores its own model choice. */
export type CreateChat = (
  id: string,
  messages: UIMessage[],
  parentId?: string,
  title?: string,
  origin?: ChatOrigin,
) => WorkspaceChat;

export type ChatTransitionsOptions = {
  transitionIntent: RefObject<number>;
  chats: RefObject<Map<string, WorkspaceChat>>;
  renderedViews: RefObject<ReadonlySet<WorkspaceChat>>;
  setActive: Dispatch<SetStateAction<WorkspaceChat>>;
  setLoad: Dispatch<SetStateAction<ChatLoad | undefined>>;
  api: typeof fetch;
  refresh: () => Promise<void>;
  createChat: CreateChat;
  sessionId: string;
};
