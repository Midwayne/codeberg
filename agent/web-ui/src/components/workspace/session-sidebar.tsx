import { useSessionSidebar, type SessionSidebarOptions } from './use-session-sidebar';
import { SidebarHeader } from './sidebar-header';
import { SidebarMenu, SidebarDelete } from './sidebar-actions';
import { SessionRow } from './session-row';
import { SidebarRename } from './rename-chat-dialog';
import { ResizeHandle, usePanelWidth } from '../resize-handle';

import { timeAgo } from '../../lib/utils';

/** Chat organization is only a view over the same resumable conversations. */
type SessionSidebarProps = SessionSidebarOptions;

export function SessionSidebar(props: SessionSidebarProps) {
  const state = useSessionSidebar(props);

  return <SessionSidebarView {...state} />;
}

type SessionSidebarViewProps = ReturnType<typeof useSessionSidebar>;

function SessionSidebarView(state: SessionSidebarViewProps) {
  const resize = usePanelWidth('sidebar');

  return (
    <aside
      id="chat-sidebar"
      style={resize.style}
      className="relative flex min-h-0 w-full flex-1 flex-col md:w-[var(--panel-width)] md:max-w-[35vw] md:flex-none md:border-r"
      aria-label="Chats"
    >
      <ResizeHandle {...resize.handle} label="Resize chats sidebar" from="md" />

      <SidebarHeader state={state} />

      <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
        {state.visible.length === 0 && (
          <p className="px-2 py-4 text-xs text-muted-foreground">
            {state.view === 'archived' ? 'No archived chats yet.' : 'No saved chats yet.'}
          </p>
        )}
        <SessionGroups state={state} />
      </div>
      <SidebarMenu state={state} />
      <SidebarRename state={state} />
      <SidebarDelete state={state} />
    </aside>
  );
}

type SessionGroupsProps = { state: Parameters<typeof SessionSidebarView>[0] };

function SessionGroups({ state }: SessionGroupsProps) {
  return state.groups
    .filter((group) => group.items.length > 0)
    .map((group) => (
      <section key={group.label} aria-label={group.label} className="mb-1">
        <h2 className="px-2 pt-3 pb-1 text-xs font-medium text-muted-foreground md:text-[0.6875rem]">{group.label}</h2>
        <ul className="space-y-px">
          {group.items.map((s) => (
            <SessionRow
              key={s.id}
              id={s.id}
              title={s.title}
              turns={s.turns}
              age={timeAgo(s.updatedAt)}
              branched={Boolean(s.parentId)}
              unread={s.unread === true && s.id !== state.currentId}
              current={s.id === state.currentId}
              scheduled={state.scheduledChatIds?.has(s.id)}
              expanded={state.menu?.id === s.id}
              onResume={state.onResume}
              triggerRef={state.triggerRef}
              setMenu={state.setMenu}
            />
          ))}
        </ul>
      </section>
    ));
}

export type SidebarMenuProps = { state: Parameters<typeof SessionSidebarView>[0] };

export type SidebarDeleteProps = { state: Parameters<typeof SessionSidebarView>[0] };

export type SidebarRenameProps = { state: Parameters<typeof SessionSidebarView>[0] };

export type SidebarHeaderProps = { state: Parameters<typeof SessionSidebarView>[0] };

export { DeleteChatDialog } from './sidebar-actions';

export { RenameChatDialog } from './rename-chat-dialog';

export { SessionActionsMenu } from './sidebar-actions';
