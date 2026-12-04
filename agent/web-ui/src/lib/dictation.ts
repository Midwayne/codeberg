/**
 * Speech-to-text for the composer through the browser's Web Speech API.
 * Recognition runs in the browser (Chrome and Edge send audio to their speech
 * service); Codeberg itself never receives audio, only the transcribed text.
 */

type SpeechAlternative = { transcript: string };

type SpeechResult = ArrayLike<SpeechAlternative> & { isFinal: boolean };

export type SpeechResultEvent = { results: ArrayLike<SpeechResult> };

export type SpeechErrorEvent = { error: string };

export type SpeechRecognitionLike = {
  lang: string;
  continuous: boolean;
  interimResults: boolean;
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

const ERROR_MESSAGES: Record<string, string> = {
  'not-allowed': 'Microphone access is blocked. Allow it in the browser’s site settings.',
  'service-not-allowed': 'This browser does not allow speech recognition here.',
  'audio-capture': 'No microphone was found.',
  network: 'Speech recognition needs a network connection in this browser.',
  'language-not-supported': 'Speech recognition does not support this browser language.',
};

/** A message for a recognition error, or empty when the error needs no notice (silence, cancel). */
export function dictationError(code: string): string {
  if (code === 'no-speech' || code === 'aborted') return '';

  return ERROR_MESSAGES[code] ?? `Speech recognition stopped: ${code}.`;
}

export type DictationOptions = {
  Recognition: SpeechRecognitionConstructor;
  lang: string;
  draft: string;
  setValue: (value: string) => void;
  onError: (message: string) => void;
  onEnd: () => void;
};

/**
 * Starts one dictation session. Interim words appear live and are replaced as
 * the recognizer settles. `abort` discards anything still pending, so a sent
 * draft is never refilled by late results.
 */
export function startDictation({ Recognition, lang, draft, setValue, onError, onEnd }: DictationOptions) {
  const recognition = new Recognition();
  let active = true;

  recognition.lang = lang;
  recognition.continuous = true;
  recognition.interimResults = true;

  recognition.onresult = (event) => {
    if (!active) return;

    const spoken = Array.from(event.results, (result) => result[0]?.transcript ?? '').join('');
    setValue(joinDictation(draft, spoken));
  };

  recognition.onerror = (event) => {
    const message = dictationError(event.error);
    if (message) onError(message);
  };

  recognition.onend = () => {
    active = false;
    onEnd();
  };

  recognition.start();

  return {
    stop: () => recognition.stop(),
    abort: () => {
      active = false;
      recognition.abort();
    },
  };
}

export type DictationSession = ReturnType<typeof startDictation>;
