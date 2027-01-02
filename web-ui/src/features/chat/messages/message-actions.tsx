import { FeedbackActions } from './message-feedback';
import { GitBranch, Pin, RefreshCw } from 'lucide-react';

import { CopyButton, IconButton } from '@/shared/ui/ui';

import { cn } from '@/shared/utils/utils';
import type { MessageActionsProps, AnyPart } from './message';

export function MessageActions({
  message,
  onRegenerate,
  onBranch,
  conversationId,
  learningEnabled,
  pinned = false,
  onTogglePin,
}: MessageActionsProps) {
  const isUser = message.role === 'user';
  const text = message.parts
    .filter((p): p is Extract<AnyPart, { type: 'text' }> => p.type === 'text')
    .map((p) => p.text)
    .join('\n\n');
  return (
    <div
      className={cn(
        'flex items-center gap-0.5 transition-opacity group-hover/message:opacity-100 focus-within:opacity-100',
        // A pinned message keeps its actions visible, so its pin shows without hovering.
        isUser && !pinned ? 'opacity-0' : 'opacity-100',
        isUser && 'flex-row-reverse',
      )}
    >
      {!isUser && text && <CopyButton text={text} className="md:size-7" />}
      {!isUser && learningEnabled && conversationId && (
        <FeedbackActions conversationId={conversationId} messageId={message.id} />
      )}
      {onTogglePin && <PinButton pinned={pinned} onToggle={onTogglePin} />}
      {onBranch && (
        <IconButton onClick={onBranch} aria-label="Branch from here" title="Branch from here" className="md:size-7">
          <GitBranch className="size-3.5" />
        </IconButton>
      )}
      {onRegenerate && (
        <IconButton onClick={onRegenerate} aria-label="Regenerate" title="Regenerate" className="md:size-7">
          <RefreshCw className="size-3.5" />
        </IconButton>
      )}
    </div>
  );
}

function PinButton({ pinned, onToggle }: { pinned: boolean; onToggle: () => void }) {
  const label = pinned ? 'Unpin message' : 'Pin message';

  return (
    <IconButton
      onClick={onToggle}
      aria-pressed={pinned}
      aria-label={label}
      title={label}
      className={cn('md:size-7', pinned && 'text-foreground')}
    >
      {/* A filled pin marks the message as pinned; selecting it unpins. */}
      <Pin className={cn('size-3.5', pinned && 'fill-current')} />
    </IconButton>
  );
}
