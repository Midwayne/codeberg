import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import type { SessionSummary } from '@/features/sessions/sessions';

export type SessionSidebarOptions = {
  projectControls?: ReactNode;
  sidebarActions?: ReactNode;
  sessions: SessionSummary[];
  scheduledChatIds?: ReadonlySet<string>;
  error?: string;
  currentId: string;
  canBranch: boolean;
  onResume: (id: string) => void;
  onNew: () => void;
  onBranch: () => void;
  onDelete: (id: string) => void;
  onSetFlags: (id: string, flags: { pinned?: boolean; archived?: boolean }) => void;
  onRename: (id: string, title: string) => void;
};

export function useSessionSidebar(options: SessionSidebarOptions) {
  const { sessions } = options;
  const [view, setView] = useState<'active' | 'archived'>('active');
  const [menu, setMenu] = useState<{ id: string; top: number; left: number }>();
  const [deleting, setDeleting] = useState<SessionSummary>();
  const [renaming, setRenaming] = useState<SessionSummary>();
  const menuRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  useSidebarMenuFocus({ menu, menuRef, triggerRef, setMenu });

  const visible = sessions.filter((s) => s.archived === (view === 'archived'));
  const groups = [
    { label: 'Pinned', items: visible.filter((s) => s.pinned) },
    { label: view === 'archived' ? 'Archived' : 'Recent', items: visible.filter((s) => !s.pinned) },
  ];
  return {
    ...options,
    onResume: useResume(options.onResume),
    setView,
    view,
    visible,
    groups,
    menu,
    setMenu,
    triggerRef,
    menuRef,
    setDeleting,
    deleting,
    setRenaming,
    renaming,
  };
}

/** Rows can reuse the same handler while the workspace replaces its navigation callback. */
function useResume(onResume: SessionSidebarOptions['onResume']) {
  const latest = useRef(onResume);

  useLayoutEffect(() => {
    latest.current = onResume;
  }, [onResume]);

  return useCallback((id: string) => latest.current(id), []);
}

type SidebarMenuFocusOptions = {
  menu: { id: string; top: number; left: number } | undefined;
  menuRef: React.RefObject<HTMLDivElement | null>;
  triggerRef: React.RefObject<HTMLButtonElement | null>;
  setMenu: React.Dispatch<React.SetStateAction<{ id: string; top: number; left: number } | undefined>>;
};

function useSidebarMenuFocus({ menu, menuRef, triggerRef, setMenu }: SidebarMenuFocusOptions) {
  useEffect(() => {
    if (!menu) return;
    menuRef.current?.querySelector('button')?.focus();
    const dismiss = (event: PointerEvent) => {
      if (
        !(event.target instanceof Node) ||
        (!menuRef.current?.contains(event.target) && !triggerRef.current?.contains(event.target))
      )
        setMenu(undefined);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        setMenu(undefined);
        triggerRef.current?.focus();
      }
    };
    const close = () => setMenu(undefined);
    document.addEventListener('pointerdown', dismiss);
    document.addEventListener('keydown', escape);
    window.addEventListener('resize', close);
    document.addEventListener('scroll', close, true);
    return () => {
      document.removeEventListener('pointerdown', dismiss);
      document.removeEventListener('keydown', escape);
      window.removeEventListener('resize', close);
      document.removeEventListener('scroll', close, true);
    };
  }, [menu]);
}
