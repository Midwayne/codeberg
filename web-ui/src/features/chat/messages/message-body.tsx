import { isCanvasDrawing } from '@/features/canvas/conversation';
import { getToolName } from 'ai';
import { Brain } from 'lucide-react';

import { ActivityChip, isToolPart } from '@/features/chat/activity/activity-chip';
import { Response } from './response';
import { ToolViewRouter } from '@/features/chat/tools/tool-views';
import { Collapsible } from '@/shared/ui/ui';
import { userPromptText } from '@/features/chat/rail/rail-model';
import { cn } from '@/shared/utils/utils';
import { staysVisible } from '@/features/chat/tools/background-subagents';
import type {
  AttachmentProps,
  AnyPart,
  ToolView,
  PartProps,
  ReasoningProps,
  Message,
} from './message';

function Attachment({ file }: AttachmentProps) {
  const name = file.filename ?? file.mediaType;
  // Saved sessions may contain arbitrary URLs; only preview local embedded attachments.
  const url = file.url.startsWith(`data:${file.mediaType};base64,`) ? file.url : undefined;
  return (
    <div className="mt-2 text-xs">
      {url && file.mediaType.startsWith('image/') ? (
        <img src={url} alt={name} className="max-h-64 max-w-full rounded-lg" />
      ) : url && file.mediaType.startsWith('audio/') ? (
        <audio controls src={url} aria-label={name} className="max-w-full" />
      ) : url && file.mediaType.startsWith('video/') ? (
        <video controls src={url} aria-label={name} className="max-h-64 max-w-full" />
      ) : null}
      <span className="break-all">{name}</span>
    </div>
  );
}

/** Folded into the activity chip; canvas drawings and sleeps stay in the reply. */
export function isActivityPart(part: AnyPart): boolean {
  if (part.type === 'reasoning') return true;

  return isToolPart(part) && !isCanvasDrawing(part as ToolView) && !staysVisible(getToolName(part as Parameters<typeof getToolName>[0]), part as ToolView);
}

export function Part({ part }: PartProps) {
  if (part.type === 'text') {
    return part.text ? <Response interactive streaming={part.state === 'streaming'}>{part.text}</Response> : null;
  }
  if (part.type === 'reasoning') {
    return <Reasoning text={part.text} />;
  }
  if (part.type === 'dynamic-tool' || part.type.startsWith('tool-')) {
    return <ToolViewRouter part={part as unknown as ToolView} />;
  }
  return null;
}

function Reasoning({ text }: ReasoningProps) {
  if (!text?.trim()) return null;
  return (
    <Collapsible icon={<Brain className="size-3.5" />} title="Reasoning">
      <Response className="space-y-2 text-xs leading-relaxed text-muted-foreground">{text}</Response>
    </Collapsible>
  );
}

type MessageBodyProps = Pick<Parameters<typeof Message>[0], 'message'> & {
  isUser: boolean;
  activityKey: string;
  firstActivityIndex: number;
  activityParts: AnyPart[];
};

export function MessageBody({ isUser, message, activityKey, firstActivityIndex, activityParts }: MessageBodyProps) {
  return (
    <div
      className={cn(
        'min-w-0 max-w-full',
        isUser ? 'user-bubble rounded-2xl px-4 py-2.5 text-base leading-normal whitespace-pre-wrap [overflow-wrap:anywhere]' : 'w-full space-y-2',
      )}
    >
      {isUser ? (
        <>
          {userPromptText(message)}
          {message.parts
            .filter((part) => part.type === 'file')
            .map((part, index) => (
              <Attachment key={index} file={part as Extract<AnyPart, { type: 'file' }>} />
            ))}
        </>
      ) : (
        message.parts.map((part, i) =>
          isActivityPart(part) ? (
            i === firstActivityIndex ? (
              <ActivityChip key="activity" parts={activityParts} activityKey={activityKey} />
            ) : null
          ) : (
            <Part key={i} part={part} />
          ),
        )
      )}
    </div>
  );
}
