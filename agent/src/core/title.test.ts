import { describe, expect, it } from 'vitest';

import { titleFromReply, titleFromText, titleTranscript } from './title.js';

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

  it('returns undefined when the reply has no title', () => {
    expect(titleFromReply('  "" \n')).toBeUndefined();
  });
});

describe('titleTranscript', () => {
  it('keeps only message text, labelled by role', () => {
    const transcript = titleTranscript([
      { id: 'u', role: 'user', parts: [{ type: 'text', text: 'why does\nlogin fail?' }] },
      { id: 'a', role: 'assistant', parts: [{ type: 'step-start' }, { type: 'text', text: 'A cookie expires.' }] },
      { id: 'e', role: 'assistant', parts: [{ type: 'step-start' }] },
    ]);

    expect(transcript).toBe('user: why does login fail?\nassistant: A cookie expires.');
  });
});
