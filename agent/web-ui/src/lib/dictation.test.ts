import { describe, expect, it, vi } from 'vitest';

import {
  dictationError,
  joinDictation,
  joinResults,
  speechRecognition,
  startDictation,
  type SpeechRecognitionLike,
  type SpeechResultEvent,
} from './dictation';

class FakeRecognition implements SpeechRecognitionLike {
  static last: FakeRecognition;

  lang = '';
  continuous = false;
  interimResults = false;
  onresult: SpeechRecognitionLike['onresult'] = null;
  onerror: SpeechRecognitionLike['onerror'] = null;
  onend: SpeechRecognitionLike['onend'] = null;
  start = vi.fn();
  stop = vi.fn();
  abort = vi.fn();

  constructor() {
    FakeRecognition.last = this;
  }

  say(...phrases: [string, boolean][]) {
    const results = phrases.map(([transcript, isFinal]) => Object.assign([{ transcript }], { isFinal }));
    this.onresult?.({ results } as SpeechResultEvent);
  }
}

function start(draft = '') {
  const setValue = vi.fn();
  const onError = vi.fn();
  const onEnd = vi.fn();
  const session = startDictation({ Recognition: FakeRecognition, lang: 'en-GB', draft, setValue, onError, onEnd });

  return { session, recognition: FakeRecognition.last, setValue, onError, onEnd };
}

describe('dictation', () => {
  it('finds the standard or prefixed recognizer and reports none otherwise', () => {
    expect(speechRecognition({ webkitSpeechRecognition: FakeRecognition })).toBe(FakeRecognition);
    expect(speechRecognition({ SpeechRecognition: FakeRecognition })).toBe(FakeRecognition);
    expect(speechRecognition({})).toBeUndefined();
  });

  it('appends speech to the typed draft with a single separating space', () => {
    expect(joinDictation('', ' where is main ')).toBe('where is main');
    expect(joinDictation('Explain', 'the watcher')).toBe('Explain the watcher');
    expect(joinDictation('Explain\n', 'the watcher')).toBe('Explain\nthe watcher');
    expect(joinDictation('Explain', '   ')).toBe('Explain');
  });

  it('joins phrases the way each browser reports them', () => {
    expect(joinResults(['hello', ' world'])).toBe('hello world');
    expect(joinResults(['hello', 'world'])).toBe('hello world');
    expect(joinResults(['hello', 'hello world', 'hello world again'])).toBe('hello world again');
    expect(joinResults(['', '  ', 'hi'])).toBe('hi');

    // A shared first word is not a repeat: no spoken word may be dropped.
    expect(joinResults(['set', 'settings page'])).toBe('set settings page');
    expect(joinResults(['no', ' no way'])).toBe('no no way');
    expect(joinResults(['go', ' go home', ' go'])).toBe('go go home go');
  });

  it('streams interim words live, replacing them as the recognizer settles', () => {
    const { recognition, setValue } = start('Explain');

    expect(recognition.start).toHaveBeenCalled();
    expect(recognition).toMatchObject({ lang: 'en-GB', continuous: true, interimResults: true });

    recognition.say(['the watch', false]);
    expect(setValue).toHaveBeenLastCalledWith('Explain the watch');

    recognition.say(['the watcher', true], [' loop', false]);
    expect(setValue).toHaveBeenLastCalledWith('Explain the watcher loop');
  });

  it('ignores results that arrive after abort so a sent draft stays cleared', () => {
    const { session, recognition, setValue } = start();

    session.abort();
    recognition.say(['late words', true]);

    expect(recognition.abort).toHaveBeenCalled();
    expect(setValue).not.toHaveBeenCalled();
  });

  it('reports actionable errors, stays quiet on silence or cancel, and signals the end', () => {
    const { recognition, onError, onEnd } = start();

    recognition.onerror?.({ error: 'no-speech' });
    recognition.onerror?.({ error: 'aborted' });
    expect(onError).not.toHaveBeenCalled();

    recognition.onerror?.({ error: 'not-allowed' });
    expect(onError).toHaveBeenCalledWith(dictationError('not-allowed'));
    expect(dictationError('bad-grammar')).toContain('bad-grammar');

    recognition.onend?.();
    expect(onEnd).toHaveBeenCalled();
  });

  it('ends the session with an error when the browser refuses to start', async () => {
    const setValue = vi.fn();
    const onError = vi.fn();
    const onEnd = vi.fn();

    class Refusing extends FakeRecognition {
      override start = vi.fn(() => {
        throw new Error('InvalidStateError');
      });
    }

    startDictation({ Recognition: Refusing, lang: 'en', draft: '', setValue, onError, onEnd });

    expect(onError).toHaveBeenCalledWith(dictationError('start-failed'));
    expect(onEnd).not.toHaveBeenCalled();

    await Promise.resolve();
    expect(onEnd).toHaveBeenCalledTimes(1);
  });
});
