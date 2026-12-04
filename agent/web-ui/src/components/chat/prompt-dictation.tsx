import { Mic, MicOff } from 'lucide-react';

import type { PromptInputViewProps } from './prompt-input';

type DictationState = Pick<PromptInputViewProps, 'listening' | 'dictationOnDevice' | 'dictationDownloading'>;

/** Says where the audio goes, so the user can tell on-device dictation from the browser's speech service. */
export function dictationTitle({ listening, dictationOnDevice, dictationDownloading }: DictationState) {
  const action = listening ? 'Stop dictation' : 'Dictate';

  if (dictationOnDevice) return `${action} (on this device)`;
  if (dictationDownloading) return `${action} (browser speech service until the on-device model downloads)`;

  return `${action} (browser speech service)`;
}

/** Speak instead of typing. Hidden in browsers without speech recognition. */
export function PromptDictation({ state }: { state: PromptInputViewProps }) {
  if (!state.dictationSupported) return null;

  const Icon = state.listening ? MicOff : Mic;

  return (
    <button
      type="button"
      disabled={state.disabled}
      onClick={state.toggleDictation}
      aria-pressed={state.listening}
      aria-label={state.listening ? 'Stop dictation' : 'Dictate'}
      title={dictationTitle(state)}
      className="inline-flex size-11 shrink-0 items-center justify-center rounded-full text-muted-foreground transition-colors hover:bg-accent hover:text-foreground disabled:opacity-30 aria-pressed:bg-accent aria-pressed:text-destructive md:size-8"
    >
      <Icon aria-hidden="true" className={state.listening ? 'size-5 motion-safe:animate-pulse md:size-4' : 'size-5 md:size-4'} />
    </button>
  );
}
