import { startDictation, type DictationSession, type SpeechRecognitionConstructor } from './dictation';
import { createLocalSpeech, type LocalSpeech, type LocalSpeechStatus } from './local-speech';

/** What the composer shows about dictation. `onDevice` is the current session's mode, or the next one's. */
export type DictationSnapshot = {
  listening: boolean;
  /** Words arrived within the last moment. */
  speaking: boolean;
  onDevice: boolean;
  localStatus: LocalSpeechStatus;
  error: string;
};

type ControllerOptions = {
  Recognition: SpeechRecognitionConstructor;
  lang: string;
  getDraft: () => string;
  setValue: (value: string) => void;
  onChange: (snapshot: DictationSnapshot) => void;
  /** Ask the browser about on-device speech; defaults to official Chrome and Edge only. */
  askOnDevice?: boolean;
};

type Controller = ControllerOptions & {
  state: DictationSnapshot;
  session: DictationSession | null;
  local: LocalSpeech;
  publish: (patch: Partial<DictationSnapshot>) => void;
  heard: () => void;
};

/** How long the bars keep dancing after the last words arrive. */
export const SPEAKING_HOLD_MS = 700;

/**
 * Runs dictation sessions, preferring on-device recognition. When the local
 * model is missing, the first session uses the browser's speech service while
 * the model downloads in the background; later sessions stay on the device.
 */
export function createDictationController(options: ControllerOptions) {
  const state: DictationSnapshot = {
    listening: false,
    speaking: false,
    onDevice: false,
    localStatus: 'unavailable',
    error: '',
  };

  function publish(patch: Partial<DictationSnapshot>) {
    Object.assign(state, patch);
    if (!state.listening) {
      state.onDevice = state.localStatus === 'available';
      state.speaking = false;
    }

    options.onChange({ ...state });
  }

  const heard = speakingSignal(state, publish);

  const local = createLocalSpeech(
    options.Recognition,
    options.lang,
    (localStatus) => publish({ localStatus }),
    options.askOnDevice,
  );
  const controller: Controller = { ...options, state, session: null, local, publish, heard };

  function toggle() {
    if (controller.session) {
      controller.session.stop();
      return;
    }

    begin(controller, local.onDevice());
    local.installInBackground();
  }

  /** Drops pending speech, e.g. right before the draft is sent. */
  function cancel() {
    const current = controller.session;
    controller.session = null;
    current?.abort();
    if (current) publish({ listening: false });
  }

  return { refresh: local.refresh, toggle, cancel };
}

/** Marks the user as speaking on each result, until words stop for a moment. */
function speakingSignal(state: DictationSnapshot, publish: Controller['publish']) {
  let quiet: ReturnType<typeof setTimeout> | undefined;

  return () => {
    clearTimeout(quiet);
    if (!state.speaking) publish({ speaking: true });

    quiet = setTimeout(() => publish({ speaking: false }), SPEAKING_HOLD_MS);
  };
}

/** Starts one session; a local session the browser refuses continues in the speech service. */
function begin(controller: Controller, processLocally: boolean) {
  const { Recognition, lang, getDraft, setValue, local, publish, heard } = controller;
  let retryInCloud = false;

  publish({ listening: true, onDevice: processLocally, error: '' });

  const current: DictationSession = startDictation({
    Recognition,
    lang,
    draft: getDraft(),
    processLocally,
    setValue,
    onError: (error) => publish({ error }),
    onSpeech: heard,
    onLocalFailure: () => {
      retryInCloud = true;
      local.markFailed();
    },
    onEnd: () => {
      if (controller.session !== current) return;

      controller.session = null;
      if (retryInCloud) begin(controller, false);
      else publish({ listening: false });
    },
  });

  controller.session = current;
}

export type DictationController = ReturnType<typeof createDictationController>;
