import type { UIMessage } from 'ai';
import { codebergDataHome } from '../../core/paths.js';
import type { MessageSearchHit } from '../../core/session-search.js';
import type { ModelSelection } from '../../core/model-types.js';

/** One persisted browser chat — UI messages verbatim, so a resume re-renders
 *  with full fidelity (tool cards, reasoning, citations). */
export interface WebSessionRecord {
  id: string;
  /** Derived from the first user message until the user renames it; shown in the sidebar. */
  title: string;
  /** Set by a rename so later message saves keep the chosen title. */
  titleEdited?: boolean;
  /** Fingerprint of the questions the current title was made from; the same questions are not titled again. */
  titledQuestions?: string;
  createdAt: number;
  updatedAt: number;
  messages: UIMessage[];
  /** Session this one was branched from, when created via Branch. */
  parentId?: string;
  /** Latest server-owned search run; browser snapshots cannot replace its messages. */
  serverRunId?: string;
  pinned?: boolean;
  archived?: boolean;
  /** When a server run last finished with a reply; does not move `updatedAt`. */
  respondedAt?: number;
  /** When the user last viewed this chat. */
  readAt?: number;
  /** This chat's own model; absent follows the default chat model from Models. */
  model?: ModelSelection;
  /** Messages the user pinned in this chat, in the order they were pinned. */
  pinnedMessageIds?: string[];
}

/** True when a finished reply arrived after the user last viewed the chat. */
export function isUnread(record: Pick<WebSessionRecord, 'respondedAt' | 'readAt'>): boolean {
  return (record.respondedAt ?? 0) > (record.readAt ?? 0);
}

/** Lightweight row for the sidebar list (no message bodies sent). */
export interface WebSessionSummary {
  id: string;
  title: string;
  updatedAt: number;
  turns: number;
  parentId?: string;
  pinned: boolean;
  archived: boolean;
  /** Present only when a finished reply has not been seen yet. */
  unread?: true;
}

export type WebSessionSearchResult = WebSessionSummary & {
  role: MessageSearchHit['role'] | 'title';
  messageId?: string;
  snippet: string;
};

export { isValidSessionId } from '../../core/session-id.js';

const MAX_SESSION_TITLE_LENGTH = 200;

/** A user-chosen title on one line, or undefined when it is empty or too long. */
export function normalizeSessionTitle(value: unknown): string | undefined {
  if (typeof value !== 'string') return undefined;

  const title = value.replace(/\s+/g, ' ').trim();

  return title && title.length <= MAX_SESSION_TITLE_LENGTH ? title : undefined;
}

export function home(env: NodeJS.ProcessEnv = process.env): string {
  return codebergDataHome(env);
}

/** Pins that still name a message in `messages`; an edit or regenerate drops the rest. */
export function keptPins(
  existing: Pick<WebSessionRecord, 'pinnedMessageIds'> | null,
  messages: UIMessage[],
): Pick<WebSessionRecord, 'pinnedMessageIds'> {
  const present = new Set(messages.map((message) => message.id));
  const kept = (existing?.pinnedMessageIds ?? []).filter((id) => present.has(id));

  return kept.length > 0 ? { pinnedMessageIds: kept } : {};
}

export function countTurns(messages: UIMessage[]): number {
  return messages.filter((m) => m.role === 'user').length;
}
