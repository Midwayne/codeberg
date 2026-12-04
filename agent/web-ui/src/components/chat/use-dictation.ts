import { useEffect, useRef, useState, type RefObject } from 'react';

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

const IDLE: DictationSnapshot = { listening: false, speaking: false, error: '' };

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

    // Abort on unmount so the microphone never stays on unseen, and so a discarded
    // controller (StrictMode mounts twice) cannot write to this composer's state.
    return () => created.dispose();
  }, []);

  useEffect(() => {
    if (disabled) controller.current?.cancel();
  }, [disabled]);

  return {
    dictationSupported: supported,
    listening: snapshot.listening,
    dictationSpeaking: snapshot.speaking,
    dictationError: snapshot.error,
    toggleDictation: () => controller.current?.toggle(),
    cancelDictation: () => controller.current?.cancel(),
  };
}

/**
 * Wraps the draft setter for every change that is not speech (typing, a chosen
 * slash command): the user takes over, so dictation stops and keeps the text.
 */
export function userEdit(setValue: (value: string) => void, cancelDictation: () => void) {
  return (value: string) => {
    cancelDictation();
    setValue(value);
  };
}

/** Keys that change or move within the draft; modifiers alone leave dictation running. */
const MODIFIER_KEYS = new Set(['Shift', 'Control', 'Alt', 'Meta', 'CapsLock']);

export function editsDraft(key: string) {
  return !MODIFIER_KEYS.has(key);
}

/**
 * While dictating, keeps the newest words and the caret in view as the draft
 * grows past its maximum height. Only speech changes the draft while listening:
 * typing, clicking, or moving the caret stops dictation first, so the caret
 * never jumps away from where the user put it.
 */
export function useFollowDictation(ref: RefObject<HTMLTextAreaElement | null>, value: string, listening: boolean) {
  useEffect(() => {
    const element = ref.current;
    if (!listening || !element) return;

    element.scrollTop = element.scrollHeight;

    // Moving the caret of an unfocused field can focus it, opening a phone's keyboard.
    if (document.activeElement === element) element.setSelectionRange(value.length, value.length);
  }, [ref, value, listening]);
}
