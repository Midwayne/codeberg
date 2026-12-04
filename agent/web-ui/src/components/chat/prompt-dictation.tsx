import { Mic, MicOff } from 'lucide-react';

import type { PromptInputViewProps } from './prompt-input';

/** Speak instead of typing. Hidden in browsers without speech recognition. */
export function PromptDictation({ state }: { state: PromptInputViewProps }) {
  if (!state.dictationSupported) return null;

  const label = state.listening ? 'Stop dictation' : 'Dictate';
  const Icon = state.listening ? MicOff : Mic;

  return (
    <button
      type="button"
      disabled={state.disabled}
      onClick={state.toggleDictation}
      aria-pressed={state.listening}
      aria-label={label}
      title={label}
      className="inline-flex size-11 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-30 aria-pressed:bg-accent aria-pressed:text-destructive"
    >
      <Icon aria-hidden="true" className={state.listening ? 'size-5 motion-safe:animate-pulse' : 'size-5'} />
    </button>
  );
}
