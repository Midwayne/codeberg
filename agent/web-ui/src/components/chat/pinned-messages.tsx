import type { UIMessage } from 'ai';
import { Pin, PinOff } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';

import { pinPreview } from '../../lib/message-pins';
import { IconButton } from '../ui';

type PinnedMessagesProps = {
  messages: UIMessage[];
  onJump: (messageId: string) => void;
  onUnpin: (messageId: string) => void;
  error?: string;
  /** Starts the list open; for tests and previews. */
  defaultOpen?: boolean;
};

/** A chat action button that opens the chat's pinned messages; each entry jumps to its message. */
export function PinnedMessages({ messages, onJump, onUnpin, error, defaultOpen = false }: PinnedMessagesProps) {
  const { open, setOpen, rootRef } = useDismissible(defaultOpen);
  const listId = useId();
  const count = messages.length;

  if (count === 0 && !error) return null;

  const jump = (messageId: string) => {
    setOpen(false);
    onJump(messageId);
  };

  return (
    <div ref={rootRef} className="relative">
      {count > 0 && (
        <button type="button" aria-expanded={open} aria-controls={listId} onClick={() => setOpen((value) => !value)}
          aria-label={`Pinned messages (${count})`} title="Pinned messages"
          className="relative inline-flex size-11 items-center justify-center rounded-lg border border-border bg-background text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring">
          <Pin aria-hidden="true" className="size-4" />
          <span aria-hidden="true" className="absolute -right-1.5 -top-1.5 min-w-4 rounded-full bg-foreground px-1 text-[10px] leading-4 font-medium text-background">
            {count}
          </span>
        </button>
      )}

      {open && count > 0 && (
        <div id={listId} className="absolute right-0 top-full z-20 mt-2 w-[min(24rem,calc(100vw-2rem))] rounded-lg border border-border bg-popover p-1 text-popover-foreground shadow-xl">
          <p className="px-2 py-1.5 text-xs font-medium text-muted-foreground">Pinned messages</p>
          <ul className="max-h-72 overflow-y-auto">
            {messages.map((message) => (
              <PinnedEntry key={message.id} message={message} onJump={() => jump(message.id)}
                onUnpin={() => onUnpin(message.id)} />
            ))}
          </ul>
        </div>
      )}

      {error && (
        <p role="alert" className="absolute right-0 top-full z-20 mt-2 w-max max-w-[min(16rem,calc(100vw-2rem))] rounded-lg border border-border bg-popover px-3 py-2 text-xs text-destructive shadow-xl">
          {error}
        </p>
      )}
    </div>
  );
}

/** Open state that closes on Escape or a click outside the root. */
function useDismissible(defaultOpen: boolean) {
  const [open, setOpen] = useState(defaultOpen);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;

    const onPointer = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setOpen(false);
    };

    document.addEventListener('pointerdown', onPointer);
    document.addEventListener('keydown', onKey);

    return () => {
      document.removeEventListener('pointerdown', onPointer);
      document.removeEventListener('keydown', onKey);
    };
  }, [open]);

  return { open, setOpen, rootRef };
}

type PinnedEntryProps = { message: UIMessage; onJump: () => void; onUnpin: () => void };

function PinnedEntry({ message, onJump, onUnpin }: PinnedEntryProps) {
  const preview = pinPreview(message);

  return (
    <li className="flex items-center gap-1">
      <button type="button" onClick={onJump} aria-label={`Jump to pinned message: ${preview}`}
        className="flex min-h-9 min-w-0 flex-1 flex-col items-start rounded-md px-2 py-1 text-left text-sm hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring">
        <span className="text-[10px] font-medium tracking-wide text-muted-foreground">
          {message.role === 'user' ? 'You' : 'Codeberg'}
        </span>
        <span className="line-clamp-2 break-words">{preview}</span>
      </button>

      <IconButton onClick={onUnpin} aria-label={`Unpin: ${preview}`} title="Unpin" className="md:size-7">
        <PinOff className="size-3.5" />
      </IconButton>
    </li>
  );
}
