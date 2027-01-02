import type { SessionSummary } from '@/features/sessions/sessions';
import type { ChatLoad } from '@/features/sessions/chat-resume';
import type { ChatReadiness } from '@/features/sessions/use-chat-readiness';
import { useChatMessagesWhile } from '@/features/sessions/use-chat-readiness';
import type { WorkspaceChat } from '@/features/sessions/workspace-chat';

import { ChatSearch } from '@/features/workspace/search/chat-search';
import { SessionSidebar } from '@/features/workspace/sidebar/session-sidebar';

import { deriveTitle } from '@/features/sessions/sessions';
import { emitSceneEvent } from '@/features/themes/scene/scene-events';

import { IconButton } from '@/shared/ui/ui';
import { X } from 'lucide-react';

import type { useWorkspaceView, WorkspaceView } from './workspace';
import { useScheduleWorkspace } from '@/features/schedules/schedule-workspace';
import { isActiveSchedule } from '@/features/schedules/schedule-summary';

type WorkspaceSidebarProps = Pick<
  Parameters<typeof useWorkspaceView>[0],
  'projectControls' | 'onSidebarClose'
> & {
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

export function WorkspaceSidebar({
  projectControls,
  desktop,
  onSidebarClose,
  sessions,
  sessionError,
  load,
  sessionId,
  active,
  readiness,
  resume,
  startNew,
  branchFrom,
  remove,
  setFlags,
  rename,
}: WorkspaceSidebarProps) {
  const schedules = useScheduleWorkspace();

  return (
    <SessionSidebar
      scheduledChatIds={new Set(schedules?.jobs?.filter(isActiveSchedule).map((job) => job.chatId))}
      projectControls={projectControls}
      sidebarActions={!desktop && <CloseChatsButton onClick={onSidebarClose} />}
      sessions={sessions}
      error={sessionError}
      currentId={load?.id ?? sessionId}
      canBranch={!load && readiness.status === 'ready' && readiness.hasMessages}
      onResume={(id) => {
        void resume(id);
        if (!desktop) onSidebarClose();
      }}
      onNew={() => {
        startNew();
        emitSceneEvent('new-chat');
        if (!desktop) onSidebarClose();
      }}
      onBranch={() => {
        void branchFrom(active.chat.messages.length - 1);
        if (!desktop) onSidebarClose();
      }}
      onDelete={remove}
      onSetFlags={setFlags}
      onRename={rename}
    />
  );
}

function CloseChatsButton({ onClick }: { onClick: () => void }) {
  return (
    <IconButton aria-label="Close chats" onClick={onClick}>
      <X className="size-4" />
    </IconButton>
  );
}

type WorkspaceSearchProps = Pick<
  Parameters<typeof WorkspaceView>[0],
  'searchOpen' | 'onSearchClose' | 'sessionId' | 'sessions' | 'active' | 'setJump' | 'resume'
>;

export function WorkspaceSearch({
  searchOpen,
  onSearchClose,
  sessionId,
  sessions,
  active,
  setJump,
  resume,
}: WorkspaceSearchProps) {
  // Follow the streaming transcript only while search is open.
  const messages = useChatMessagesWhile(active.chat, searchOpen);

  return (
    <ChatSearch
      open={searchOpen}
      onClose={onSearchClose}
      currentId={sessionId}
      currentTitle={sessions.find((item) => item.id === sessionId)?.title ?? deriveTitle(messages)}
      currentMessages={messages}
      currentFlags={{
        archived: sessions.find((item) => item.id === sessionId)?.archived ?? false,
        pinned: sessions.find((item) => item.id === sessionId)?.pinned ?? false,
      }}
      onSelect={(id, messageId) => {
        if (messageId) setJump({ sessionId: id, messageId, nonce: Date.now() + Math.random() });
        void resume(id);
      }}
    />
  );
}
