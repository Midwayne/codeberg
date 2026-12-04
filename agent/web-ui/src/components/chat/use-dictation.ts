import { useEffect, useRef, useState } from 'react';

import { speechRecognition, startDictation, type DictationSession } from '../../lib/dictation';

type DictationOptions = {
  value: string;
  setValue: (value: string) => void;
  disabled: boolean;
};

/** Microphone dictation into the composer draft; `supported` is false where the browser lacks speech recognition. */
export function useDictation({ value, setValue, disabled }: DictationOptions) {
  const [supported] = useState(() => Boolean(speechRecognition()));
  const [listening, setListening] = useState(false);
  const [dictationError, setDictationError] = useState('');
  const session = useRef<DictationSession | null>(null);

  // Abort on unmount or when the composer is disabled so the mic never stays on unseen.
  useEffect(() => () => session.current?.abort(), []);

  useEffect(() => {
    if (disabled) session.current?.abort();
  }, [disabled]);

  function start() {
    const Recognition = speechRecognition();
    if (!Recognition) return;

    setDictationError('');
    setListening(true);

    session.current = startDictation({
      Recognition,
      lang: navigator.language,
      draft: value,
      setValue,
      onError: setDictationError,
      onEnd: () => {
        session.current = null;
        setListening(false);
      },
    });
  }

  function toggleDictation() {
    if (session.current) session.current.stop();
    else start();
  }

  /** Discards pending speech, e.g. right before the draft is sent. */
  function cancelDictation() {
    session.current?.abort();
  }

  return { dictationSupported: supported, listening, dictationError, toggleDictation, cancelDictation };
}
