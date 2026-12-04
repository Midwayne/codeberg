/**
 * Speech-to-text for the composer through the browser's Web Speech API.
 * Recognition runs in the browser: on this device when its model is installed
 * (`processLocally`), otherwise through the browser's speech service. Codeberg
 * itself never receives audio, only the transcribed text.
 */

type SpeechAlternative = { transcript: string };

type SpeechResult = ArrayLike<SpeechAlternative> & { isFinal: boolean };

export type SpeechResultEvent = { results: ArrayLike<SpeechResult> };

export type SpeechErrorEvent = { error: string };

export type SpeechRecognitionLike = {
  lang: string;
  continuous: boolean;
  interimResults: boolean;
  processLocally?: boolean;
  onresult: ((event: SpeechResultEvent) => void) | null;
  onerror: ((event: SpeechErrorEvent) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
  abort: () => void;
};

export type SpeechRecognitionConstructor = new () => SpeechRecognitionLike;

type SpeechScope = {
  SpeechRecognition?: SpeechRecognitionConstructor;
  webkitSpeechRecognition?: SpeechRecognitionConstructor;
};

/** The browser's recognizer, or undefined where dictation is unavailable (Firefox, tests). */
export function speechRecognition(scope: object = globalThis): SpeechRecognitionConstructor | undefined {
  const speech = scope as SpeechScope;

  return speech.SpeechRecognition ?? speech.webkitSpeechRecognition;
}

/** Appends spoken text to the draft typed before dictation started, with one separating space. */
export function joinDictation(draft: string, spoken: string): string {
  const text = spoken.trim();
  if (!text) return draft;
  if (!draft || /\s$/.test(draft)) return draft + text;

  return `${draft} ${text}`;
}

/**
 * Combines a session's results into one phrase. The recognizer is the source of
 * truth: each transcript is kept exactly as returned. The only change is a space
 * where two results would otherwise touch (Safari does not start later results
 * with one, Chrome on desktop does).
 */
export function joinResults(pieces: string[]): string {
  let spoken = '';

  for (const piece of pieces) {
    const touching = /\S$/.test(spoken) && /^\S/.test(piece);

    spoken += touching ? ` ${piece}` : piece;
  }

  return spoken.trim();
}

const ERROR_MESSAGES: Record<string, string> = {
  'not-allowed': 'Microphone access is blocked. Allow it in the browser’s site settings.',
  'service-not-allowed': 'This browser does not allow speech recognition here.',
  'audio-capture': 'No microphone was found.',
  'start-failed': 'Speech recognition could not start. Try again.',
  network: 'Speech recognition needs a network connection in this browser.',
  'language-not-supported': 'Speech recognition does not support this browser language.',
};

/** A message for a recognition error, or empty when the error needs no notice (silence, cancel). */
export function dictationError(code: string): string {
  if (code === 'no-speech' || code === 'aborted') return '';

  return ERROR_MESSAGES[code] ?? `Speech recognition stopped: ${code}.`;
}

/** Errors meaning the on-device model cannot serve this session, while the speech service still might. */
const LOCAL_FAILURES = new Set(['language-not-supported', 'service-not-allowed']);

export type DictationOptions = {
  Recognition: SpeechRecognitionConstructor;
  lang: string;
  draft: string;
  /** Keep audio on this device; only set when the local model is available. */
  processLocally?: boolean;
  setValue: (value: string) => void;
  onError: (message: string) => void;
  /** Words arrived; drives the listening animation. */
  onSpeech?: () => void;
  /** A local session failed in a way the speech service may not; no error is shown. */
  onLocalFailure?: () => void;
  onEnd: () => void;
};

/**
 * Starts one dictation session. Interim words appear live and are replaced as
 * the recognizer settles. `abort` discards anything still pending, so a sent
 * draft is never refilled by late results.
 */
export function startDictation(options: DictationOptions) {
  const { Recognition, lang, draft, processLocally = false, setValue, onEnd } = options;
  const recognition = new Recognition();
  let active = true;

  recognition.lang = lang;
  recognition.continuous = true;
  recognition.interimResults = true;
  if (processLocally) recognition.processLocally = true;

  recognition.onresult = (event) => {
    if (!active) return;

    const spoken = joinResults(Array.from(event.results, (result) => result[0]?.transcript ?? ''));
    setValue(joinDictation(draft, spoken));
    options.onSpeech?.();
  };

  recognition.onerror = (event) => reportError(options, event.error);

  recognition.onend = () => {
    active = false;
    onEnd();
  };

  try {
    recognition.start();
  } catch {
    // No `onend` follows a refused start; end the session after the caller has stored it.
    active = false;
    reportError(options, 'start-failed');
    queueMicrotask(onEnd);
  }

  return {
    stop: () => recognition.stop(),
    abort: () => {
      active = false;
      recognition.abort();
    },
  };
}

function reportError({ processLocally, onError, onLocalFailure }: DictationOptions, code: string) {
  if (processLocally && onLocalFailure && LOCAL_FAILURES.has(code)) {
    onLocalFailure();
    return;
  }

  const message = dictationError(code);
  if (message) onError(message);
}

export type DictationSession = ReturnType<typeof startDictation>;
