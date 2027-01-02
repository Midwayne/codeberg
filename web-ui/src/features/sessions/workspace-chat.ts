import { Chat } from '@ai-sdk/react';
import type { ChatInit, ChatTransport, UIMessage } from 'ai';

import { RunTransport } from './run-transport';
import { TurnQueue } from './turn-queue';
import { chatPersistence } from './workspace-persistence';
import { persistingTransport } from './persisting-transport';
import { reloadWorkspaceChat } from './chat-reload';
import type { ModelSelection } from '@/features/models/models';
import { ChatModelChoice, chatModelTransport } from './chat-model';
import { emitSceneEvent, sceneEventForFinish } from '@/features/themes/scene/scene-events';

import type { ChatOrigin, WorkspaceChat, WorkspaceChatSave } from './types';

export type {
  ChatOrigin,
  CreateChat,
  WorkspaceChat,
  WorkspaceChatSave,
} from './types';

interface CreateWorkspaceChatOptions {
  id: string;
  messages: UIMessage[];
  title?: string;
  parentId?: string;
  origin?: ChatOrigin;
  transport?: ChatTransport<UIMessage>;
  persist: (record: WorkspaceChatSave) => Promise<void>;
  /** Save a model change on a chat the server already has. */
  persistModel?: (model: ModelSelection | null) => Promise<void>;
  /** Called after each save with the chat's messages. */
  onPersist?: (messages: readonly UIMessage[]) => void;
  serverOwned?: boolean;
}

/** Creates one independently streaming chat whose completion persists to its owning session. */
export function createWorkspaceChat(options: CreateWorkspaceChatOptions): WorkspaceChat {
  const { id, messages, title, parentId, transport, persist, onPersist, serverOwned = transport === undefined } = options;
  let disposed = false;
  const runTransport = transport instanceof RunTransport ? transport : transport ? undefined : new RunTransport();
  const model = new ChatModelChoice(options.origin?.model ?? null, options.origin?.saved === true, options.persistModel);
  const persistence = chatPersistence({
    serverOwned,
    serverSaved: () => runTransport?.accepted === true,
    serverRun: options.origin?.serverRun,
    id,
    get title() { return workspace.title; },
    get parentId() { return workspace.parentId; },
    model,
    persist,
    onPersist,
    disposed: () => disposed,
    setMessages: (next) => { chat.messages = next; },
  });
  const savedTransport = persistingTransport(chatModelTransport(transport ?? runTransport!, model), persistence.submit);
  const chat = new Chat<UIMessage>({
    id,
    messages,
    transport: savedTransport,
    onFinish: withSceneEvent(persistence.onFinish),
  });
  const turns = createTurnQueue(chat, savedTransport.isPending, runTransport, persistence.serverRun);

  const workspace: WorkspaceChat = {
    id,
    title,
    parentId,
    chat,
    model,
    setModel: (next) => model.choose(next),
    turns,
    persistence: persistence.state,
    draft: { text: '' },
    createdAt: Date.now(),
    save: () => persistence.save(chat.messages),
    reload: (record) => reloadWorkspaceChat(workspace, record, persistence.settled, () => runTransport?.reset()),
    get disposed() { return disposed; },
    dispose: async () => {
      disposed = true;
      turns.dispose();
      await persistence.settled();
    },
  };

  return workspace;
}

type FinishHandler = NonNullable<ChatInit<UIMessage>['onFinish']>;

/* Saves the finished turn, then tells the theme's scene how the reply ended. */
function withSceneEvent(persist: FinishHandler): FinishHandler {
  return (finish) => {
    persist(finish);

    const event = sceneEventForFinish(finish);
    if (event) emitSceneEvent(event);
  };
}

function createTurnQueue(chat: Chat<UIMessage>, isPending: () => boolean, transport?: RunTransport, serverRun?: () => boolean) {
  transport?.bindMessages(() => chat.messages, serverRun);

  return new TurnQueue(chat, transport ? {
    stop: async () => {
      if (isPending() && !transport.isReplaying) {
        return false;
      }
      await transport.stop(chat.id);
      return true;
    },
    retry: () => transport.retry(chat),
    synchronize: () => transport.synchronize(chat),
  } : undefined);
}
