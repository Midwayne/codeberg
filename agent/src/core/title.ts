import type { UIMessage } from 'ai';

/** Build a short session title from free-form text. */
export function titleFromText(text: string, empty = 'New chat'): string {
  const clean = text.replace(/\s+/g, ' ').trim();
  if (!clean) {
    return empty;
  }

  return clean.length > 60 ? `${clean.slice(0, 59)}…` : clean;
}

/** Title a chat by the text of its first user message. */
export function titleFromMessages(messages: readonly UIMessage[]): string {
  const first = messages.find((message) => message.role === 'user');
  const text = (first?.parts ?? [])
    .filter((part) => part.type === 'text')
    .map((part) => part.text)
    .join(' ');

  return titleFromText(text, 'New chat');
}

/** Longest slice of one question a title request sends. */
const TITLE_QUESTION_CHARS = 300;

/** Words a first question may have and still serve as the title without asking a model. */
const SHORT_QUESTION_WORDS = 6;

/**
 * The user's questions, oldest first, for a title request. Answers, tool calls,
 * and files are left out: the questions name the topic, and answers are long.
 */
export function titleTranscript(messages: readonly UIMessage[]): string {
  return messages
    .filter((message) => message.role === 'user')
    .map((message) => messageText(message).replace(/\s+/g, ' ').trim().slice(0, TITLE_QUESTION_CHARS))
    .filter((text) => text)
    .map((text) => `- ${text}`)
    .join('\n');
}

/** True when a first question is already a short title, so no model call is needed. */
export function isShortQuestion(messages: readonly UIMessage[]): boolean {
  const first = messages.find((message) => message.role === 'user');
  const text = first ? messageText(first).trim() : '';

  return text !== '' && !text.includes('\n') && text.split(/\s+/).length <= SHORT_QUESTION_WORDS;
}

function messageText(message: UIMessage): string {
  return message.parts
    .filter((part) => part.type === 'text')
    .map((part) => part.text)
    .join(' ');
}

/** A model's title reply as a sidebar title; undefined when nothing usable is left. */
export function titleFromReply(reply: string): string | undefined {
  const firstLine = reply.trim().split('\n')[0] ?? '';

  // Markdown first, then a `Title:` label, then whatever markup wrapped the label.
  const clean = firstLine
    .replace(/^[\s"'`*#_]+/, '')
    .replace(/^title\s*:\s*/i, '')
    .replace(/^[\s"'`*#_]+|[\s"'`*_.!?:;,]+$/g, '');

  return clean ? titleFromText(clean, '') : undefined;
}
