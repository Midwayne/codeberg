import type { UIMessage } from 'ai';

import { isScheduledFollowUp } from '@/features/schedules/messages';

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

/** Punctuation a title does not end with. `*` and `_` stay: they end names like `**kwargs_`. */
const TRAILING = /[\s.!?:;,]+$/;

/* The first question names a chat; the third renames it once the topic has settled. */
const TITLE_TURNS = new Set([1, 3]);

/**
 * Messages the user wrote, oldest first. A scheduled follow-up has the user
 * role so the model reads it as a prompt, but the agent wrote it.
 */
export function userQuestions(messages: readonly UIMessage[]): UIMessage[] {
  return messages.filter((message) => message.role === 'user' && !isScheduledFollowUp(message));
}

/**
 * True when this turn may name the chat: the newest message is the user's first
 * or third question, and the chat did not open with only an attachment. A turn a
 * scheduled follow-up started never names the chat.
 */
export function isTitleTurn(messages: readonly UIMessage[]): boolean {
  const newest = [...messages].reverse().find((message) => message.role === 'user');
  if (!newest || isScheduledFollowUp(newest)) return false;

  const questions = userQuestions(messages);
  if (!TITLE_TURNS.has(questions.length)) return false;

  return titleTranscript(questions.slice(0, 1)) !== '';
}

/** Title a chat by the text of its first user message. */
export function titleFromMessages(messages: readonly UIMessage[]): string {
  const first = userQuestions(messages)[0];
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
  return userQuestions(messages)
    .map((message) => messageText(message).replace(/\s+/g, ' ').trim().slice(0, TITLE_QUESTION_CHARS))
    .filter((text) => text)
    .map((text) => `- ${text}`)
    .join('\n');
}

/** True when a first question already reads as a whole title, so no model call is needed. */
export function isShortQuestion(messages: readonly UIMessage[]): boolean {
  const first = userQuestions(messages)[0];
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
  const clean = line.replace(TRAILING, '');

  return clean ? titleFromText(clean, '') : undefined;
}

/**
 * A short first question as the chat's title, ending like a model's title:
 * "why does login fail?" becomes "why does login fail".
 */
export function shortQuestionTitle(messages: readonly UIMessage[]): string {
  const question = titleFromMessages(messages);

  return question.replace(TRAILING, '') || question;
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

/* Marks a model wraps a whole title in; underscores are left, since `__init__` is a name. */
const WRAPPERS = ['**', '*', '"', "'", '`'];

/**
 * Strips a markdown heading, a `Title:` label, and marks wrapping the whole
 * line. Marks inside the title stay, so `#include Paths` and `__init__ Errors`
 * keep their names.
 */
function cleanTitleLine(line: string): string {
  const unlabelled = unwrap(line.trim().replace(/^#+\s+/, ''))
    .replace(/^(\*\*)?title\s*:\s*(\*\*)?\s*/i, '');

  return unwrap(unlabelled.trim());
}

/** Removes matching marks around the whole text, repeatedly: `"**Title**"` becomes `Title`. */
function unwrap(text: string): string {
  const mark = WRAPPERS.find((wrapper) =>
    text.length >= wrapper.length * 2 && text.startsWith(wrapper) && text.endsWith(wrapper));
  if (!mark) return text;

  return unwrap(text.slice(mark.length, text.length - mark.length).trim());
}
