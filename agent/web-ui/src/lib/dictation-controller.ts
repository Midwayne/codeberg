import { startDictation, type DictationSession, type SpeechRecognitionConstructor } from './dictation';
import { createLocalSpeech, type LocalSpeech, type LocalSpeechStatus } from './local-speech';

/** What the composer shows about dictation. `onDevice` is the current session's mode, or the next one's. */
export type DictationSnapshot = {
  listening: boolean;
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
};

/**
 * Runs dictation sessions, preferring on-device recognition. When the local
 * model is missing, the first session uses the browser's speech service while
 * the model downloads in the background; later sessions stay on the device.
 */
export function createDictationController(options: ControllerOptions) {
  const state: DictationSnapshot = { listening: false, onDevice: false, localStatus: 'unavailable', error: '' };

  function publish(patch: Partial<DictationSnapshot>) {
    Object.assign(state, patch);
    if (!state.listening) state.onDevice = state.localStatus === 'available';
    options.onChange({ ...state });
  }

  const local = createLocalSpeech(
    options.Recognition,
    options.lang,
    (localStatus) => publish({ localStatus }),
    options.askOnDevice,
  );
  const controller: Controller = { ...options, state, session: null, local, publish };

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

/** Starts one session; a local session the browser refuses continues in the speech service. */
function begin(controller: Controller, processLocally: boolean) {
  const { Recognition, lang, getDraft, setValue, local, publish } = controller;
  let retryInCloud = false;

  publish({ listening: true, onDevice: processLocally, error: '' });

  const current: DictationSession = startDictation({
    Recognition,
    lang,
    draft: getDraft(),
    processLocally,
    setValue,
    onError: (error) => publish({ error }),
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
