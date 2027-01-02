import type { UIMessage } from 'ai';
import { Pin, PinOff, X } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';

import { pinPreview } from './message-pins';
import { IconButton } from '@/shared/ui/ui';

type PinnedMessagesProps = {
  messages: UIMessage[];
  onJump: (messageId: string) => void;
  /** Absent while a response runs: pins change only between responses. */
  onUnpin?: (messageId: string) => void;
  error?: string;
  onDismissError?: () => void;
  /** Starts the list open; for tests and previews. */
  defaultOpen?: boolean;
};

/** A chat action button that opens the chat's pinned messages; each entry jumps to its message. */
export function PinnedMessages({ messages, onJump, onUnpin, error, onDismissError, defaultOpen = false }: PinnedMessagesProps) {
  const count = messages.length;
  const { open, setOpen, rootRef } = useDismissible(defaultOpen, count > 0);
  const listId = useId();

  if (count === 0 && !error) return null;

  const jump = (messageId: string) => {
    setOpen(false);
    onJump(messageId);
  };

  return (
    <div ref={rootRef} className="relative">
      {count > 0 && <PinsButton count={count} open={open} listId={listId} onToggle={() => setOpen((value) => !value)} />}

      {/* The list and any error stack in one column, so neither covers the other. */}
      <div className="absolute right-0 top-full z-20 mt-2 flex w-max flex-col items-end gap-2">
        {open && count > 0 && (
          <div id={listId} className="w-[min(24rem,calc(100vw-2rem))] rounded-lg border border-border bg-popover p-1 text-popover-foreground shadow-xl">
            <p className="px-2 py-1.5 text-xs font-medium text-muted-foreground">Pinned messages</p>
            <ul className="max-h-72 overflow-y-auto">
              {messages.map((message) => (
                <PinnedEntry key={message.id} message={message} onJump={() => jump(message.id)}
                  onUnpin={onUnpin && (() => onUnpin(message.id))} />
              ))}
            </ul>
          </div>
        )}

        {error && <PinErrorNote message={error} onDismiss={onDismissError} />}
      </div>
    </div>
  );
}

type PinsButtonProps = { count: number; open: boolean; listId: string; onToggle: () => void };

function PinsButton({ count, open, listId, onToggle }: PinsButtonProps) {
  return (
    <button type="button" aria-expanded={open} aria-controls={listId} onClick={onToggle}
      aria-label={`Pinned messages (${count})`} title="Pinned messages"
      className="relative inline-flex size-11 items-center justify-center rounded-lg border border-border bg-background text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring">
      <Pin aria-hidden="true" className="size-4" />
      <span aria-hidden="true" className="absolute -right-1.5 -top-1.5 min-w-4 rounded-full bg-primary px-1 text-[0.6875rem] leading-4 font-medium text-primary-foreground">
        {count}
      </span>
    </button>
  );
}

function PinErrorNote({ message, onDismiss }: { message: string; onDismiss?: () => void }) {
  return (
    <div role="alert" className="flex max-w-[min(16rem,calc(100vw-2rem))] items-start gap-1 rounded-lg border border-border bg-popover py-1 pl-3 pr-1 text-xs text-destructive shadow-xl">
      <p className="py-1">{message}</p>
      {onDismiss && (
        <IconButton onClick={onDismiss} aria-label="Dismiss" title="Dismiss" className="size-6 shrink-0 md:size-6">
          <X className="size-3.5" />
        </IconButton>
      )}
    </div>
  );
}

/** Open state that closes on Escape, a click outside the root, or when nothing is left to show. */
function useDismissible(defaultOpen: boolean, hasContent: boolean) {
  const [open, setOpen] = useState(defaultOpen);
  const rootRef = useRef<HTMLDivElement>(null);

  // Unpinning the last entry closes the list, so the next pin does not reopen it unasked.
  useEffect(() => {
    if (!hasContent) setOpen(false);
  }, [hasContent]);

  useEffect(() => {
    if (!open) return;

    const onPointer = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      // Another layer (a dialog or panel) already handled this Escape.
      if (event.key !== 'Escape' || event.defaultPrevented) return;

      event.preventDefault();
      setOpen(false);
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

type PinnedEntryProps = { message: UIMessage; onJump: () => void; onUnpin?: () => void };

function PinnedEntry({ message, onJump, onUnpin }: PinnedEntryProps) {
  const preview = pinPreview(message);

  return (
    <li className="flex items-center gap-1">
      <button type="button" onClick={onJump} aria-label={`Jump to pinned message: ${preview}`}
        className="flex min-h-9 min-w-0 flex-1 flex-col items-start rounded-md px-2 py-1 text-left text-sm hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring">
        <span className="text-[0.6875rem] font-medium tracking-wide text-muted-foreground">
          {message.role === 'user' ? 'You' : 'Codeberg'}
        </span>
        {/* Stretch to the button's width: as a start-aligned flex item the clamped text would size to its full length. */}
        <span className="line-clamp-2 min-w-0 self-stretch [overflow-wrap:anywhere]">{preview}</span>
      </button>

      <IconButton onClick={onUnpin} disabled={!onUnpin} aria-label={`Unpin: ${preview}`}
        title={onUnpin ? 'Unpin' : 'Unpin after the response finishes'} className="md:size-7">
        <PinOff className="size-3.5" />
      </IconButton>
    </li>
  );
}
