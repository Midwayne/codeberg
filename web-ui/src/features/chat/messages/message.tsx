import { MessageBody, isActivityPart } from './message-body';
import { MessageActions } from './message-actions';
import { ScheduledFollowUp } from './scheduled-follow-up';
import { isScheduledFollowUp } from '@/features/schedules/messages';

import type { UIMessage } from 'ai';

import { memo } from 'react';

import { cn } from '@/shared/utils/utils';

export type AnyPart = UIMessage['parts'][number];

/** Loose view over the tool-part union (`tool-<name>` and `dynamic-tool`). */
export interface ToolView {
  type: string;
  toolName?: string;
  toolCallId?: string;
  state?: string;
  input?: unknown;
  output?: unknown;
  errorText?: string;
}

type MessageProps = {
  message: UIMessage;
  onRegenerate?: () => void;
  /** Branches through this message's `index`; a stable callback keeps earlier rows memoized. */
  onBranch?: (index: number) => void;
  index?: number;
  /** Stable id written to the DOM so the tick rail can scroll here. */
  domId?: string;
  conversationId?: string;
  learningEnabled?: boolean;
  pinned?: boolean;
  /** Pins or unpins by message id; a stable callback keeps earlier rows memoized. */
  onTogglePin?: (messageId: string) => void;
};

/** Earlier messages keep their object identity while a reply streams, so they skip re-rendering. */
export const Message = memo(function Message({
  message,
  onRegenerate,
  onBranch: branchThrough,
  index = 0,
  domId,
  conversationId,
  learningEnabled = true,
  pinned = false,
  onTogglePin: togglePin,
}: MessageProps) {
  const onBranch = branchThrough ? () => branchThrough(index) : undefined;
  const onTogglePin = togglePin && message.id ? () => togglePin(message.id) : undefined;
  const isUser = message.role === 'user';
  const scheduled = isScheduledFollowUp(message);
  const showActions = !scheduled && Boolean(onRegenerate || onBranch || onTogglePin || (!isUser && message.parts.length > 0));
  const activityParts = isUser ? [] : message.parts.filter(isActivityPart);
  const firstActivityIndex = isUser ? -1 : message.parts.findIndex(isActivityPart);

  // Preserve reply DOM while skipping off-screen code/table layout on activation.
  return (
    <div
      data-message-id={domId ?? message.id}
      data-pinned={pinned || undefined}
      style={isUser ? undefined : { contentVisibility: 'auto', containIntrinsicSize: 'auto 400px' }}
      className={cn('group/message flex scroll-mt-3 flex-col gap-1', isUser && !scheduled ? 'items-end' : 'items-start')}
    >
      {scheduled ? <ScheduledFollowUp message={message} /> : <MessageBody
        isUser={isUser}
        message={message}
        activityKey={domId ?? message.id}
        firstActivityIndex={firstActivityIndex}
        activityParts={activityParts}
      />}
      {showActions && (
        <MessageActions
          message={message}
          conversationId={conversationId}
          learningEnabled={learningEnabled}
          onRegenerate={onRegenerate}
          onBranch={onBranch}
          pinned={pinned}
          onTogglePin={onTogglePin}
        />
      )}
    </div>
  );
});

export type AttachmentProps = { file: Extract<AnyPart, { type: 'file' }> };

export type PartProps = { part: AnyPart };

export type ReasoningProps = { text: string };

export type MessageActionsProps = {
  message: UIMessage;
  onRegenerate?: () => void;
  onBranch?: () => void;
  conversationId?: string;
  learningEnabled: boolean;
  pinned?: boolean;
  onTogglePin?: () => void;
};
