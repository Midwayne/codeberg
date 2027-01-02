import type { Dispatch, ReactNode, RefObject, SetStateAction } from 'react';

import type { ChatModels } from '@/features/models/models';
import type { SessionSummary } from '@/features/sessions/sessions';
import type { ChatLoad, WorkspaceChat } from '@/features/sessions/types';
import type { ChatReadiness } from '@/features/sessions/use-chat-readiness';

export type WorkspaceJump = {
  sessionId: string;
  messageId: string;
  nonce: number;
};

/** Narrow header state shared by App and WorkspaceHeader without creating an import cycle. */
export type WorkspaceHeaderState = {
  desktop: boolean;
  sidebarOpen: boolean;
  setSidebarOpen: Dispatch<SetStateAction<boolean | undefined>>;
  settingsOpen: boolean;
  setSettingsOpen: Dispatch<SetStateAction<boolean>>;
  modelsOpen: boolean;
  setModelsOpen: Dispatch<SetStateAction<boolean>>;
  searchOpen: boolean;
  setSearchOpen: Dispatch<SetStateAction<boolean>>;
  trainingOpen: boolean;
  setTrainingOpen: Dispatch<SetStateAction<boolean>>;
  trainingEnabled: boolean;
  learningBusy: boolean;
  searchButton: RefObject<HTMLButtonElement | null>;
  settingsButton: RefObject<HTMLButtonElement | null>;
  modelsButton: RefObject<HTMLButtonElement | null>;
};

export type WorkspaceSidebarProps = {
  projectControls?: ReactNode;
  onSidebarClose: () => void;
  desktop: boolean;
  sessions: SessionSummary[];
  sessionError: string;
  load?: ChatLoad;
  sessionId: string;
  active: WorkspaceChat;
  readiness: ChatReadiness;
  resume: (id: string) => Promise<void>;
  startNew: () => void;
  branchFrom: (throughIndex: number) => Promise<void>;
  remove: (id: string) => Promise<void>;
  setFlags: (id: string, flags: { pinned?: boolean; archived?: boolean }) => Promise<void>;
  rename: (id: string, title: string) => Promise<void>;
};

export type WorkspaceSearchProps = {
  searchOpen: boolean;
  onSearchClose: () => void;
  sessionId: string;
  sessions: SessionSummary[];
  active: WorkspaceChat;
  setJump: Dispatch<SetStateAction<WorkspaceJump | undefined>>;
  resume: (id: string) => Promise<void>;
};

export type WorkspaceConversationProps = {
  active: WorkspaceChat;
  renderedViews: RefObject<ReadonlySet<WorkspaceChat>>;
  load?: ChatLoad;
  sessions: SessionSummary[];
  resume: (id: string) => Promise<void>;
  cancelResume: () => void;
  learningEnabled: boolean;
  chatModels?: ChatModels;
  branchFrom: (throughIndex: number) => Promise<void>;
  jump?: WorkspaceJump;
  sessionId: string;
};
