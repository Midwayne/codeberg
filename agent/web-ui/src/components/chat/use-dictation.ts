import { useEffect, useRef, useState } from 'react';

import { speechRecognition } from '../../lib/dictation';
import {
  createDictationController,
  type DictationController,
  type DictationSnapshot,
} from '../../lib/dictation-controller';

type DictationOptions = {
  value: string;
  setValue: (value: string) => void;
  disabled: boolean;
};

const IDLE: DictationSnapshot = { listening: false, onDevice: false, localStatus: 'unavailable', error: '' };

/**
 * Microphone dictation into the composer draft, on this device when the browser
 * can. `dictationSupported` is false where the browser lacks speech recognition.
 */
export function useDictation({ value, setValue, disabled }: DictationOptions) {
  const [snapshot, setSnapshot] = useState(IDLE);
  const draft = useRef(value);
  const setter = useRef(setValue);
  const controller = useRef<DictationController | null>(null);
  const [supported] = useState(() => Boolean(speechRecognition()));

  useEffect(() => {
    draft.current = value;
    setter.current = setValue;
  });

  useEffect(() => {
    const Recognition = speechRecognition();
    if (!Recognition) return;

    const created = createDictationController({
      Recognition,
      lang: navigator.language,
      getDraft: () => draft.current,
      setValue: (next) => setter.current(next),
      onChange: setSnapshot,
    });

    controller.current = created;
    void created.refresh();

    // Abort on unmount so the microphone never stays on unseen.
    return () => created.cancel();
  }, []);

  useEffect(() => {
    if (disabled) controller.current?.cancel();
  }, [disabled]);

  return {
    dictationSupported: supported,
    listening: snapshot.listening,
    dictationOnDevice: snapshot.onDevice,
    dictationDownloading: snapshot.localStatus === 'downloading',
    dictationError: snapshot.error,
    toggleDictation: () => controller.current?.toggle(),
    cancelDictation: () => controller.current?.cancel(),
  };
}
