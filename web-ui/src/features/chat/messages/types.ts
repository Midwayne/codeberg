import type { UIMessage } from 'ai';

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
