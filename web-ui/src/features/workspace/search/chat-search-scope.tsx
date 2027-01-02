import { MessageSquare, Pin, Search } from 'lucide-react';

import type { ChatSearchScope } from './chat-search-api';
import { cn } from '@/shared/utils/utils';

const SCOPES: { scope: ChatSearchScope; label: string; Icon: typeof Search }[] = [
  { scope: 'all', label: 'All chats', Icon: Search },
  { scope: 'pinned-chats', label: 'Pinned chats', Icon: MessageSquare },
  { scope: 'pinned-messages', label: 'Pinned messages', Icon: Pin },
];

type ChatSearchScopeToggleProps = {
  scope: ChatSearchScope;
  onChange: (scope: ChatSearchScope) => void;
};

/** Narrows a search to pinned chats or pinned messages; typing focus stays in the search box. */
export function ChatSearchScopeToggle({ scope, onChange }: ChatSearchScopeToggleProps) {
  return (
    <div role="group" aria-label="Search in" className="flex flex-wrap gap-1.5 border-b border-border px-4 py-2">
      {SCOPES.map(({ scope: value, label, Icon }) => (
        <button
          key={value}
          type="button"
          aria-pressed={scope === value}
          // A click keeps focus in the search box so typing continues; Tab still reaches these buttons.
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => onChange(value)}
          className={cn(
            'inline-flex min-h-8 items-center gap-1.5 rounded-full border px-3 text-xs transition-colors focus-visible:outline-2 focus-visible:outline-ring',
            scope === value
              ? 'border-primary bg-primary text-primary-foreground'
              : 'border-border text-muted-foreground hover:bg-accent hover:text-foreground',
          )}
        >
          <Icon aria-hidden="true" className="size-3.5" />
          {label}
        </button>
      ))}
    </div>
  );
}

/** What an empty result list says for each scope. */
export function emptyScopeMessage(scope: ChatSearchScope, query: string): string {
  if (query.trim()) {
    return scope === 'all' ? 'No matches found.' : `No matches in ${scope === 'pinned-chats' ? 'pinned chats' : 'pinned messages'}.`;
  }

  if (scope === 'pinned-chats') return 'No pinned chats yet. Pin a chat from its ⋯ menu in the sidebar.';

  if (scope === 'pinned-messages') return 'No pinned messages yet. Pin one from the actions under a message.';

  return 'Search answers in this chat and all other chats, including archived.';
}
