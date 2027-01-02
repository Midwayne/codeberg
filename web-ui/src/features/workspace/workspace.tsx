import { WorkspaceSidebar, WorkspaceSearch } from './workspace-controls';

import { WorkspaceConversation } from './workspace-conversation';

import { useWorkspaceSession } from '@/features/sessions/use-workspace-session';
import { useState, type ReactNode } from 'react';

import type { ChatModels } from '@/features/models/models';
import { Dialog } from '@/shared/ui/ui';

import { useMediaQuery } from '@/shared/hooks/use-media-query';
import { useScheduledChatNavigation } from '@/features/sessions/use-scheduled-chat-navigation';

/**
 * Composes the chat and sidebar around the shared session lifecycle.
 */
type WorkspaceProps = {
  projectControls?: ReactNode;
  sidebarOpen: boolean;
  onSidebarClose: () => void;
  learningEnabled: boolean;
  chatModels?: ChatModels;
  searchOpen: boolean;
  onSearchClose: () => void;
};

export function Workspace(props: WorkspaceProps) {
  const state = useWorkspaceView(props);

  return <WorkspaceView {...state} />;
}

export function useWorkspaceView({
  projectControls,
  sidebarOpen,
  onSidebarClose,
  learningEnabled,
  chatModels,
  searchOpen,
  onSearchClose,
}: WorkspaceProps) {
  const session = useWorkspaceSession();
  useScheduledChatNavigation(session.resume);
  const [jump, setJump] = useState<{ sessionId: string; messageId: string; nonce: number }>();
  const desktop = useMediaQuery('(min-width: 768px)');
  const sidebar = (
    <WorkspaceSidebar
      {...session}
      projectControls={projectControls}
      desktop={desktop}
      onSidebarClose={onSidebarClose}
    />
  );
  return {
    ...session,
    desktop,
    sidebarOpen,
    sidebar,
    onSidebarClose,
    learningEnabled,
    chatModels,
    jump,
    searchOpen,
    onSearchClose,
    setJump,
  };
}

export type WorkspaceViewProps = ReturnType<typeof useWorkspaceView>;

export function WorkspaceView(state: WorkspaceViewProps) {
  return (
    <div className="flex min-h-0 min-w-0 flex-1">
      {state.desktop && state.sidebarOpen && state.sidebar}
      {!state.desktop && (
        <Dialog
          motion="drawer"
          open={state.sidebarOpen}
          label="Projects and chats"
          onClose={state.onSidebarClose}
          className="m-0 h-dvh max-h-none w-[min(20rem,calc(100vw-3rem))] max-w-none rounded-none border-r border-border bg-card shadow-none"
        >
          {state.sidebar}
        </Dialog>
      )}
      <WorkspaceConversation {...state} />
      <WorkspaceSearch
        searchOpen={state.searchOpen}
        onSearchClose={state.onSearchClose}
        sessionId={state.sessionId}
        sessions={state.sessions}
        active={state.active}
        setJump={state.setJump}
        resume={state.resume}
      />
    </div>
  );
}
