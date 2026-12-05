import type { UIMessage } from 'ai';

/** Longest title, ellipsis included. */
const TITLE_CHARS = 60;

/** Build a short session title from free-form text. */
export function titleFromText(text: string, empty = 'New chat'): string {
  const clean = text.replace(/\s+/g, ' ').trim();
  if (!clean) {
    return empty;
  }

  return clean.length > TITLE_CHARS ? `${clean.slice(0, TITLE_CHARS - 1)}…` : clean;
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

/** True when a first question already reads as a whole title, so no model call is needed. */
export function isShortQuestion(messages: readonly UIMessage[]): boolean {
  const first = messages.find((message) => message.role === 'user');
  const text = first ? messageText(first).trim() : '';

  if (!text || text.includes('\n')) return false;

  // Longer text would be cut off with an ellipsis by `titleFromText`.
  return text.split(/\s+/).length <= SHORT_QUESTION_WORDS && text.length <= TITLE_CHARS;
}

function messageText(message: UIMessage): string {
  return message.parts
    .filter((part) => part.type === 'text')
    .map((part) => part.text)
    .join(' ');
}

/**
 * A model's title reply as a sidebar title; undefined when nothing usable is left.
 * The title is asked for inside `<title>` tags; the last complete one wins.
 */
export function titleFromReply(reply: string): string | undefined {
  // Some providers return their reasoning inline; an unclosed block never reached the answer.
  const visible = reply.replace(/<(think|thinking|reasoning)>[\s\S]*?<\/\1>/gi, '');
  if (/<(think|thinking|reasoning)>/i.test(visible)) return undefined;

  const tagged = [...visible.matchAll(/<title>([\s\S]*?)<\/title>/gi)].at(-1)?.[1];

  // A model that ignored the tags: the first line that is not a preamble.
  const lines = tagged === undefined
    ? visible.replace(/<\/?title>/gi, '').split('\n')
    : [tagged.replace(/\s+/g, ' ')];

  const line = lines.map(cleanTitleLine).find((text) => text && !isPreamble(text)) ?? '';
  const clean = line.replace(/[\s"'`*_.!?:;,]+$/, '');

  return clean ? titleFromText(clean, '') : undefined;
}

/* Lines a model puts before the title, such as "Sure! Here's a title." */
const PREAMBLE = /^(sure|okay|ok|certainly|of course|here(?:'s| is| are))\b/i;

/**
 * A line introducing the title rather than the title itself: one ending in a
 * colon, or an opener like "Sure" that also mentions a title or ends a sentence,
 * so a title such as "OK Button Styling" is kept.
 */
function isPreamble(text: string): boolean {
  if (text.endsWith(':')) return true;

  return PREAMBLE.test(text) && (/[.!]$/.test(text) || /\btitle\b/i.test(text));
}

/** Strips markdown and a `Title:` label. */
function cleanTitleLine(line: string): string {
  return line
    .trim()
    .replace(/^[\s"'`*#_]+/, '')
    .replace(/^title\s*:\s*/i, '')
    .replace(/^[\s"'`*#_]+|[\s"'`*_]+$/g, '');
}
