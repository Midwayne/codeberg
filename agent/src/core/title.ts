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

/** Longest slice of one message a title request sends. */
const TITLE_MESSAGE_CHARS = 600;

/** The chat's text, oldest first, for a title request; tool calls and files are left out. */
export function titleTranscript(messages: readonly UIMessage[]): string {
  return messages
    .map((message) => {
      const text = message.parts
        .filter((part) => part.type === 'text')
        .map((part) => part.text)
        .join(' ');

      return { role: message.role, text: titleFromText(text, '').slice(0, TITLE_MESSAGE_CHARS) };
    })
    .filter((line) => line.text)
    .map((line) => `${line.role}: ${line.text}`)
    .join('\n');
}

/** A model's title reply as a sidebar title; undefined when nothing usable is left. */
export function titleFromReply(reply: string): string | undefined {
  const firstLine = reply.trim().split('\n')[0] ?? '';

  const clean = firstLine
    .replace(/^\s*title\s*:\s*/i, '')
    .replace(/^[\s"'`*#]+|[\s"'`*.!?:;,]+$/g, '');

  return clean ? titleFromText(clean, '') : undefined;
}
