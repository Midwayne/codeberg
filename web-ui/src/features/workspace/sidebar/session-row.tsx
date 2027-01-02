import { memo } from 'react';
import { Clock, GitBranch, MoreHorizontal } from 'lucide-react';

import { cn } from '@/shared/utils/utils';
import { IconButton } from '@/shared/ui/ui';
import type { useSessionSidebar } from './use-session-sidebar';

type SessionRowProps = Pick<ReturnType<typeof useSessionSidebar>, 'onResume' | 'triggerRef' | 'setMenu'> & {
  id: string;
  title: string;
  turns: number;
  age: string;
  branched: boolean;
  unread: boolean;
  current: boolean;
  scheduled?: boolean;
  expanded: boolean;
};

export const SessionRow = memo(function SessionRow(row: SessionRowProps) {
  return (
    <li
      className={cn(
        'group/sess flex items-center gap-0.5 rounded-md pr-1 text-sm transition-colors hover:bg-accent md:text-[0.8125rem]',
        row.current && 'bg-accent',
      )}
    >
      <button
        type="button"
        onClick={() => row.onResume(row.id)}
        aria-current={row.current ? 'true' : undefined}
        className="min-w-0 flex-1 px-2 py-3 text-left md:py-1.5"
        title={row.title}
      >
        <SessionTitle row={row} />
        <span className="mt-1 block truncate text-xs text-muted-foreground md:mt-0 md:text-[0.6875rem] md:leading-4">
          {row.age} · {row.turns} turn{row.turns === 1 ? '' : 's'}
        </span>
      </button>
      <IconButton
        onClick={(event) => {
          if (row.expanded) {
            row.setMenu(undefined);
            return;
          }
          row.triggerRef.current = event.currentTarget;
          const bounds = event.currentTarget.getBoundingClientRect();
          row.setMenu({
            id: row.id,
            top: Math.max(8, Math.min(bounds.bottom, window.innerHeight - 140)),
            left: Math.max(8, bounds.right - 144),
          });
        }}
        aria-label={`Actions for ${row.title}`}
        aria-expanded={row.expanded}
        aria-haspopup="menu"
        className={cn(ROW_ACTIONS, row.current && 'pointer-fine:opacity-100')}
      >
        <MoreHorizontal className="size-4 md:size-3.5" />
      </IconButton>
    </li>
  );
});

/** Mouse users reveal row actions on hover; touch keeps them visible. */
const ROW_ACTIONS =
  'hover:bg-background md:size-6 pointer-fine:opacity-0 pointer-fine:group-hover/sess:opacity-100 pointer-fine:focus-visible:opacity-100 pointer-fine:aria-expanded:opacity-100';

function ScheduleBadge({ active }: { active?: boolean }) {
  return active && <span role="img" aria-label="Has active scheduled runs or background tools" title="Has active scheduled runs or background tools" className="shrink-0 text-muted-foreground">
    <Clock className="size-3" aria-hidden="true" />
  </span>;
}

function SessionTitle({ row }: { row: SessionRowProps }) {
  const { unread } = row;

  return (
    <span className="flex min-w-0 items-center gap-1">
      {row.branched && <GitBranch className="size-3 shrink-0 text-muted-foreground" aria-label="Branched chat" />}
      <ScheduleBadge active={row.scheduled} />
      <span className={cn('line-clamp-2 leading-5 text-foreground md:line-clamp-1', unread && 'font-semibold')}>{row.title}</span>
      <UnreadDot unread={unread} />
    </span>
  );
}

function UnreadDot({ unread }: { unread: boolean }) {
  return unread && <span role="img" aria-label="Unread response" title="Unread response"
    className="ml-auto size-2 shrink-0 rounded-full bg-primary" />;
}
