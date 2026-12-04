import type { UIMessage } from 'ai';
import { ChevronDown, Pin, PinOff } from 'lucide-react';
import { useId, useState } from 'react';

import { pinPreview } from '../../lib/message-pins';
import { cn } from '../../lib/utils';
import { IconButton } from '../ui';

type PinnedMessagesProps = {
  messages: UIMessage[];
  onJump: (messageId: string) => void;
  onUnpin: (messageId: string) => void;
  error?: string;
  /** Starts the list expanded; for tests and previews. */
  defaultOpen?: boolean;
};

/** A bar above the transcript listing the chat's pinned messages; each entry jumps to its message. */
export function PinnedMessages({ messages, onJump, onUnpin, error, defaultOpen = false }: PinnedMessagesProps) {
  const [open, setOpen] = useState(defaultOpen);
  const listId = useId();

  const jump = (messageId: string) => {
    setOpen(false);
    onJump(messageId);
  };

  if (messages.length === 0 && !error) return null;

  return (
    <nav aria-label="Pinned messages" className="shrink-0 border-b border-border bg-background"
      onKeyDown={(event) => {
        if (event.key === 'Escape') setOpen(false);
      }}>
      <div className="mx-auto max-w-4xl px-4 sm:px-8">
        {messages.length > 0 && (
          <button type="button" aria-expanded={open} aria-controls={listId} onClick={() => setOpen((value) => !value)}
            className="flex min-h-9 w-full items-center gap-2 text-xs text-muted-foreground hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring">
            <Pin aria-hidden="true" className="size-3.5" />
            <span className="font-medium">Pinned · {messages.length}</span>
            {!open && <span className="min-w-0 flex-1 truncate text-left">{pinPreview(messages[messages.length - 1]!)}</span>}
            <ChevronDown aria-hidden="true" className={cn('ml-auto size-3.5 transition-transform', open && 'rotate-180')} />
          </button>
        )}

        {open && messages.length > 0 && (
          <ul id={listId} className="max-h-64 overflow-y-auto pb-2">
            {messages.map((message) => (
              <PinnedEntry key={message.id} message={message} onJump={() => jump(message.id)}
                onUnpin={() => onUnpin(message.id)} />
            ))}
          </ul>
        )}

        {error && <p role="alert" className="py-1.5 text-xs text-destructive">{error}</p>}
      </div>
    </nav>
  );
}

type PinnedEntryProps = { message: UIMessage; onJump: () => void; onUnpin: () => void };

function PinnedEntry({ message, onJump, onUnpin }: PinnedEntryProps) {
  const preview = pinPreview(message);

  return (
    <li className="flex items-center gap-1">
      <button type="button" onClick={onJump} aria-label={`Jump to pinned message: ${preview}`}
        className="flex min-h-9 min-w-0 flex-1 items-baseline gap-2 rounded-md px-2 text-left text-sm hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring">
        <span className="shrink-0 text-[10px] font-medium tracking-wide text-muted-foreground">
          {message.role === 'user' ? 'You' : 'Codeberg'}
        </span>
        <span className="min-w-0 truncate">{preview}</span>
      </button>

      <IconButton onClick={onUnpin} aria-label={`Unpin: ${preview}`} title="Unpin" className="md:size-7">
        <PinOff className="size-3.5" />
      </IconButton>
    </li>
  );
}
