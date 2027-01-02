import { useState } from 'react';
import { Mic } from 'lucide-react';

import type { usePromptInput } from './use-prompt-input';

import './prompt-dictation.css';

type PromptInputState = ReturnType<typeof usePromptInput>;

const BARS = [0, 1, 2, 3];

/**
 * Speak instead of typing. Hidden in browsers without speech recognition.
 * Starting blooms the button and turns the mic into sound bars that dance
 * while words arrive; stopping folds them back into the mic (see the CSS).
 */
export function PromptDictation({ state }: { state: PromptInputState }) {
  // The start and stop bursts play only after a click, never on first render.
  const [armed, setArmed] = useState(false);

  if (!state.dictationSupported) return null;

  const label = state.listening ? 'Stop dictation' : 'Dictate';

  return (
    <button
      type="button"
      disabled={state.disabled}
      onClick={() => {
        setArmed(true);
        state.toggleDictation();
      }}
      aria-pressed={state.listening}
      aria-label={label}
      title={label}
      data-armed={armed}
      data-speaking={state.listening && state.dictationSpeaking}
      className="dictation-mic relative inline-flex size-11 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-30 md:size-8"
    >
      <span aria-hidden="true" className="dictation-ping" />
      <span aria-hidden="true" className="dictation-bloom" />
      <Mic aria-hidden="true" className="dictation-icon size-5 md:size-4" />
      <span aria-hidden="true" className="dictation-bars">
        {BARS.map((bar) => (
          <span key={bar} className="dictation-bar" style={{ '--i': bar } as React.CSSProperties} />
        ))}
      </span>
    </button>
  );
}
