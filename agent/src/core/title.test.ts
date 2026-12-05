import { describe, expect, it } from 'vitest';

import { isShortQuestion, titleFromReply, titleFromText, titleTranscript } from './title.js';

describe('titleFromText', () => {
  it('returns the empty fallback for blank input', () => {
    expect(titleFromText('')).toBe('New chat');
    expect(titleFromText('   \n\t  ', '(untitled)')).toBe('(untitled)');
  });

  it('collapses whitespace', () => {
    expect(titleFromText('  why does\n  login   fail? ')).toBe('why does login fail?');
  });

  it('truncates long titles with an ellipsis', () => {
    const long = 'a'.repeat(80);
    const title = titleFromText(long);
    expect(title.length).toBe(60);
    expect(title.endsWith('…')).toBe(true);
    expect(title.slice(0, 59)).toBe('a'.repeat(59));
  });
});

describe('titleFromReply', () => {
  it('strips labels, quotes, and trailing punctuation a model adds', () => {
    expect(titleFromReply('Title: "Fix login redirect loop."\nextra')).toBe('Fix login redirect loop');
  });

  it('strips a markdown-bold label', () => {
    expect(titleFromReply('**Title:** Fix login redirect')).toBe('Fix login redirect');
  });

  it('skips inline reasoning and a preamble line', () => {
    expect(titleFromReply('<think>\nThe user asks about login.\n</think>\nLogin Bug Fix')).toBe('Login Bug Fix');
    expect(titleFromReply("Here's a title:\n\nLogin Bug Fix")).toBe('Login Bug Fix');
    expect(titleFromReply('<think>still thinking')).toBeUndefined();
  });

  it('returns undefined when the reply has no title', () => {
    expect(titleFromReply('  "" \n')).toBeUndefined();
  });
});

describe('titleTranscript', () => {
  it('keeps only the user questions, without answers', () => {
    const transcript = titleTranscript([
      { id: 'u', role: 'user', parts: [{ type: 'text', text: 'why does\nlogin fail?' }] },
      { id: 'a', role: 'assistant', parts: [{ type: 'text', text: 'A cookie expires.' }] },
      { id: 'u2', role: 'user', parts: [{ type: 'text', text: 'and logout?' }] },
    ]);

    expect(transcript).toBe('- why does login fail?\n- and logout?');
  });
});

it('sends up to 300 characters of each question', () => {
  const long = `${'context '.repeat(20)}the SSO redirect loops`;

  expect(titleTranscript([{ id: 'u', role: 'user', parts: [{ type: 'text', text: long }] }])).toBe(`- ${long}`);
});

describe('isShortQuestion', () => {
  const ask = (text: string) => [{ id: 'u', role: 'user' as const, parts: [{ type: 'text' as const, text }] }];

  it('accepts a one-line question of up to six words', () => {
    expect(isShortQuestion(ask('why does login fail?'))).toBe(true);
  });

  it('rejects long, multi-line, or empty questions', () => {
    expect(isShortQuestion(ask('why does the login page fail after a redirect'))).toBe(false);
    expect(isShortQuestion(ask('fix this\nstack trace'))).toBe(false);
    expect(isShortQuestion(ask('  '))).toBe(false);
  });
});
