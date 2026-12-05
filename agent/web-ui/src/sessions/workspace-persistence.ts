import type { ChatInit, UIMessage } from 'ai';

import { deriveTitle } from '../lib/sessions';
import { ChatSaveState } from './chat-save-state';
import { interruptedMessages } from './interrupted-messages';
import type { WorkspaceChatSave } from './workspace-chat';
import type { ChatModelChoice } from './chat-model';

type PersistenceOptions = {
  serverOwned?: boolean;
  /** The server accepted the finished turn as a run and saves it without a browser upload. */
  serverSaved?: () => boolean;
  /** The saved record already belongs to a server run, which keeps its messages and ignores browser copies. */
  serverRun?: boolean;
  id: string;
  title?: string;
  parentId?: string;
  /** Message saves carry only a choice the server has not stored yet. */
  model?: ChatModelChoice;
  persist: (record: WorkspaceChatSave) => Promise<void>;
  onPersist?: (messages: readonly UIMessage[]) => void;
  disposed: () => boolean;
  setMessages: (messages: UIMessage[]) => void;
};

/** Serialize submission and completion writes so older snapshots cannot overwrite newer turns. */
export function chatPersistence(options: PersistenceOptions) {
  let saving = Promise.resolve();
  let latest: UIMessage[] = [];
  let serverRun = options.serverRun === true;
  const state = new ChatSaveState(() => save(latest));

  // Only a server-owned chat with no unsaved model choice can skip a message save.
  const serverKeeps = () => options.serverOwned === true && options.model?.forMessageSave() === undefined;

  const enqueue = (task: () => Promise<void> | void): Promise<void> => {
    saving = saving.catch(() => undefined).then(() => (options.disposed() ? undefined : task()));

    return saving;
  };

  const save = (messages: UIMessage[]): Promise<void> => {
    if (options.disposed() || !messages.length) return Promise.resolve();

    latest = messages;
    const record = saveRecord(options, messages);

    return enqueue(() => writeRecord(options, state, record));
  };

  // The server stores a submitted message when it admits the run, so a chat it owns needs no upload first.
  const submit = (messages: UIMessage[]): Promise<void> => {
    if (!serverRun || !serverKeeps()) return save(messages);

    latest = messages;

    return enqueue(() => options.onPersist?.(messages));
  };

  // A turn the server ran is already on disk.
  const finishedOnServer = (messages: UIMessage[]) => {
    if (!serverKeeps() || !options.serverSaved?.()) return false;

    serverRun = true;
    void enqueue(() => {
      state.saved();
      options.onPersist?.(messages);
    });

    return true;
  };

  return { save, submit, state, onFinish: finishPersistence(options, save, finishedOnServer),
    serverRun: () => serverRun, settled: () => saving.catch(() => undefined) };
}

function saveRecord(options: PersistenceOptions, messages: UIMessage[]): WorkspaceChatSave {
  return {
    id: options.id,
    title: options.title ?? deriveTitle(messages),
    messages,
    ...(options.parentId ? { parentId: options.parentId } : {}),
  };
}

async function writeRecord(options: PersistenceOptions, state: ChatSaveState, record: WorkspaceChatSave) {
  // Read when this save runs: an earlier save may already have stored the choice.
  const model = options.model?.forMessageSave();
  if (model !== undefined) record.model = model;

  try {
    await options.persist(record);
    options.model?.messageSaved(record.model);
    state.saved();
    options.onPersist?.(record.messages);
  } catch (error) {
    state.failed(error);
    throw error;
  }
}

function finishPersistence(
  options: PersistenceOptions,
  save: (messages: UIMessage[]) => Promise<void>,
  finishedOnServer: (messages: UIMessage[]) => boolean,
): NonNullable<ChatInit<UIMessage>['onFinish']> {
  return ({ messages, isError, isAbort }) => {
    if (options.disposed() || finishedOnServer(messages)) return;

    const finished = !options.serverOwned && (isAbort || isError)
      ? interruptedMessages(messages, isError ? 'Response interrupted. Retry to continue.' : 'Stopped by user.')
      : messages;
    if (!options.serverOwned && (isAbort || isError)) options.setMessages(finished);

    void save(finished).catch(() => undefined);
  };
}
