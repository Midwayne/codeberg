import { useState } from 'react';
import { Mic } from 'lucide-react';

import type { PromptInputViewProps } from './prompt-input';

import './prompt-dictation.css';

type DictationState = Pick<PromptInputViewProps, 'listening' | 'dictationOnDevice' | 'dictationDownloading'>;

const BARS = [0, 1, 2, 3];

/** Says where the audio goes, so the user can tell on-device dictation from the browser's speech service. */
export function dictationTitle({ listening, dictationOnDevice, dictationDownloading }: DictationState) {
  const action = listening ? 'Stop dictation' : 'Dictate';

  if (dictationOnDevice) return `${action} (on this device)`;
  if (dictationDownloading) return `${action} (browser speech service until the on-device model downloads)`;

  return `${action} (browser speech service)`;
}

type StatusProps = { state: PromptInputViewProps; placement: 'inline' | 'stacked' };

const PLACEMENT = {
  // Beside the composer tools on wider screens; its own line on phones, where that row is full.
  inline: 'hidden min-w-0 truncate px-2 sm:block',
  stacked: 'block px-2 pb-1 sm:hidden',
};

/**
 * Visible while listening, so touch users (who get no tooltip) can see where the audio goes.
 * Announced politely to screen readers; only the placement on screen is ever announced.
 */
export function PromptDictationStatus({ state, placement }: StatusProps) {
  if (!state.dictationSupported || !state.listening) return null;

  return (
    <span aria-live="polite" className={`dictation-status text-xs text-muted-foreground ${PLACEMENT[placement]}`}>
      {state.dictationOnDevice ? 'Listening · on this device' : 'Listening · browser speech service'}
    </span>
  );
}

/**
 * Speak instead of typing. Hidden in browsers without speech recognition.
 * Starting blooms the button and turns the mic into sound bars that dance
 * while words arrive; stopping folds them back into the mic (see the CSS).
 */
export function PromptDictation({ state }: { state: PromptInputViewProps }) {
  // The start and stop bursts play only after a click, never on first render.
  const [armed, setArmed] = useState(false);

  if (!state.dictationSupported) return null;

  return (
    <button
      type="button"
      disabled={state.disabled}
      onClick={() => {
        setArmed(true);
        state.toggleDictation();
      }}
      aria-pressed={state.listening}
      aria-label={state.listening ? 'Stop dictation' : 'Dictate'}
      title={dictationTitle(state)}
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
