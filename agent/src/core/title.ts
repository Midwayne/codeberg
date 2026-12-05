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
  // Some providers return their reasoning inline; an unclosed block never reached the answer.
  const visible = reply.replace(/<think>[\s\S]*?<\/think>/gi, '');
  if (/<think>/i.test(visible)) return undefined;

  const line = visible.split('\n').map(cleanTitleLine).find((text) => text && !text.endsWith(':')) ?? '';
  const clean = line.replace(/[\s"'`*_.!?:;,]+$/, '');

  return clean ? titleFromText(clean, '') : undefined;
}

/** Strips markdown and a `Title:` label; a line still ending in a colon is a preamble such as "Here's a title:". */
function cleanTitleLine(line: string): string {
  return line
    .trim()
    .replace(/^[\s"'`*#_]+/, '')
    .replace(/^title\s*:\s*/i, '')
    .replace(/^[\s"'`*#_]+|[\s"'`*_]+$/g, '');
}
