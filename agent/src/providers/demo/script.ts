import type { LanguageModelV4CallOptions, LanguageModelV4Content, LanguageModelV4Prompt } from '@ai-sdk/provider';

import { EXTRACTION_SYSTEM } from '../../core/learning/knowledge-prompt.js';
import { CHAT_TITLE_SYSTEM } from '../../core/prompts/chat-title.js';
import { titleFromText } from '../../core/title.js';
import { demoAnswer, demoFailure } from './answer.js';

/** The read-only daemon tool the demo agent calls before answering. */
const DEMO_TOOL = 'grep';

const FALLBACK_KEYWORD = 'chunk';

/*
 * How long the model thinks before reasoning text streams, in stream delays, so
 * the UI's thinking state stays visible: about 1.5 s, or 10 s when asked to
 * "think", at the default 20 ms delay. A zero delay keeps every turn instant.
 */
const THINK_BEATS = 75;
const LONG_THINK_BEATS = 500;

/*
 * Knowledge extraction works for about 5 s at the default delay, so the header's
 * learning indicator, which polls every 2 s, has time to show.
 */
const LEARNING_BEATS = 250;

/** A valid extraction reply that saves nothing, so the learning job completes. */
const NO_KNOWLEDGE = JSON.stringify({ action: 'none', reason: 'The demo agent has nothing to learn.' });

/** What the scripted model does on one call: content to stream, or an error to raise. */
export type DemoTurn =
  | { kind: 'content'; content: LanguageModelV4Content[]; finish: 'stop' | 'tool-calls'; thinkBeats: number }
  | { kind: 'error'; message: string };

/**
 * Picks the demo model's reply from the request alone, so every chat works
 * without an API key: titles get a `<title>`, a fresh question gets a real
 * `grep` call through the daemon, and a tool result gets a markdown answer.
 */
export function demoTurn(options: LanguageModelV4CallOptions): DemoTurn {
  const question = lastUserText(options.prompt);

  if (isTitleRequest(options.prompt)) {
    // The transcript lists every question as a `- ` bullet; the newest names the title.
    const newest = question.split('\n').at(-1) ?? '';

    return text(`<title>${titleFromText(newest.replace(/^- /, ''), 'Demo chat')}</title>`);
  }

  if (isLearningRequest(options.prompt)) return text(NO_KNOWLEDGE, LEARNING_BEATS);

  if (/\bfail\b/i.test(question)) return { kind: 'error', message: demoFailure() };

  const toolOutput = lastToolOutput(options.prompt);
  if (toolOutput !== undefined) return answerWith(question, toolOutput);

  const canSearch = options.tools?.some((tool) => tool.type === 'function' && tool.name === DEMO_TOOL);
  if (!canSearch || /\bplain\b/i.test(question)) return answerWith(question, undefined);

  return searchFor(question);
}

function searchFor(question: string): DemoTurn {
  const pattern = keyword(question);

  const content: LanguageModelV4Content[] = [
    { type: 'reasoning', text: `The user asked about "${pattern}". I'll grep the project before answering.` },
    { type: 'text', text: `Searching the project for \`${pattern}\`.` },
    {
      type: 'tool-call',
      toolCallId: `demo-${Date.now().toString(36)}`,
      toolName: DEMO_TOOL,
      input: JSON.stringify({ pattern, literal: true, limit: 5 }),
    },
  ];

  return { kind: 'content', content, finish: 'tool-calls', thinkBeats: thinkBeats(question) };
}

function answerWith(question: string, toolOutput: string | undefined): DemoTurn {
  const content: LanguageModelV4Content[] = [
    { type: 'reasoning', text: 'Writing a sample answer that covers the common markdown parts.' },
    { type: 'text', text: demoAnswer(question, toolOutput) },
  ];

  return { kind: 'content', content, finish: 'stop', thinkBeats: thinkBeats(question) };
}

function text(value: string, beats = 0): DemoTurn {
  return { kind: 'content', content: [{ type: 'text', text: value }], finish: 'stop', thinkBeats: beats };
}

function thinkBeats(question: string): number {
  return /\bthink\b/i.test(question) ? LONG_THINK_BEATS : THINK_BEATS;
}

/** Only the chat titler's own prompt, so another prompt that mentions `<title>` still gets a chat reply. */
function isTitleRequest(prompt: LanguageModelV4Prompt): boolean {
  return prompt.some((message) => message.role === 'system' && message.content === CHAT_TITLE_SYSTEM);
}

/** Background knowledge extraction, queued after an answer is rated Solved or Mostly correct. */
function isLearningRequest(prompt: LanguageModelV4Prompt): boolean {
  return prompt.some((message) => message.role === 'system' && message.content.startsWith(EXTRACTION_SYSTEM));
}

function lastUserText(prompt: LanguageModelV4Prompt): string {
  const user = [...prompt].reverse().find((message) => message.role === 'user');
  if (!user) return '';

  return user.content
    .map((part) => (part.type === 'text' ? part.text : ''))
    .join(' ')
    .trim();
}

/** The newest tool result, when it comes after the newest user message. */
function lastToolOutput(prompt: LanguageModelV4Prompt): string | undefined {
  const last = prompt.at(-1);
  if (last?.role !== 'tool') return undefined;

  const result = last.content.find((part) => part.type === 'tool-result');
  if (!result) return undefined;

  return JSON.stringify('value' in result.output ? result.output.value : result.output);
}

/** The longest word in the question: a stand-in for what a model would search for. */
function keyword(question: string): string {
  const words = question.match(/[A-Za-z_][A-Za-z0-9_]{3,}/g) ?? [];

  return words.reduce((longest, word) => (word.length > longest.length ? word : longest), '') || FALLBACK_KEYWORD;
}
