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
  it('reads the title from the last <title> tag, ignoring text around it', () => {
    expect(titleFromReply("Sure! Here's one:\n<title>Login redirect loop</title>\nHope that helps.")).toBe('Login redirect loop');
    expect(titleFromReply('<title>Draft</title> or better: <title>SSO login\nloop</title>')).toBe('SSO login loop');
    expect(titleFromReply('<think>maybe <title>Wrong</title></think><title>Right one</title>')).toBe('Right one');
  });

  it('falls back to the first line when the tags are incomplete', () => {
    expect(titleFromReply('<title>Login redirect loop')).toBe('Login redirect loop');
  });

  it('strips labels, quotes, and trailing punctuation a model adds', () => {
    expect(titleFromReply('Title: "Fix login redirect loop."\nextra')).toBe('Fix login redirect loop');
  });

  it('strips a markdown-bold label', () => {
    expect(titleFromReply('**Title:** Fix login redirect')).toBe('Fix login redirect');
  });

  it('keeps marks that belong to code names while stripping wrapping markdown', () => {
    expect(titleFromReply('<title>__init__ Import Errors</title>')).toBe('__init__ Import Errors');
    expect(titleFromReply('<title>#include Path Issues</title>')).toBe('#include Path Issues');
    expect(titleFromReply('<title>Fix **kwargs_</title>')).toBe('Fix **kwargs_');
    expect(titleFromReply('## **Login Bug**')).toBe('Login Bug');
  });

  it('skips inline reasoning and a preamble line', () => {
    expect(titleFromReply('<think>\nThe user asks about login.\n</think>\nLogin Bug Fix')).toBe('Login Bug Fix');
    expect(titleFromReply("Here's a title:\n\nLogin Bug Fix")).toBe('Login Bug Fix');
    expect(titleFromReply('<think>still thinking')).toBeUndefined();
    expect(titleFromReply('<thinking>The user asks about SSO</thinking>\nSSO Login Loop')).toBe('SSO Login Loop');
    expect(titleFromReply("Sure! Here's a title.\n\nLogin Redirect Failure")).toBe('Login Redirect Failure');
    expect(titleFromReply('OK Button Styling')).toBe('OK Button Styling');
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

  it('sends the first 300 characters of each question, past the 60-character title cut', () => {
    const long = `${'context '.repeat(50)}the SSO redirect loops`;

    expect(titleTranscript([{ id: 'u', role: 'user', parts: [{ type: 'text', text: long }] }])).toBe(`- ${long.slice(0, 300)}`);
  });
});

describe('isShortQuestion', () => {
  const ask = (text: string) => [{ id: 'u', role: 'user' as const, parts: [{ type: 'text' as const, text }] }];

  it('accepts a one-line question of up to six words', () => {
    expect(isShortQuestion(ask('why does login fail?'))).toBe(true);
  });

  it('rejects a few long words that would be cut off as a title', () => {
    expect(isShortQuestion(ask('explain /home/user/codeberg/core/src/chunker/treesitter_language_registry.c please'))).toBe(false);
  });

  it('rejects long, multi-line, or empty questions', () => {
    expect(isShortQuestion(ask('why does the login page fail after a redirect'))).toBe(false);
    expect(isShortQuestion(ask('fix this\nstack trace'))).toBe(false);
    expect(isShortQuestion(ask('  '))).toBe(false);
  });
});
