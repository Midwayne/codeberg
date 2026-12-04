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
  speech: SpeakingSignal;
  disposed: boolean;
  /** The user stopped the session; a failing local session must not restart in the cloud. */
  stopping: boolean;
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

  // Filled in below; `publish` and the local-speech callback only run after that.
  const controller = { ...options, state, session: null, disposed: false, stopping: false } as Controller;

  controller.publish = (patch) => publish(controller, patch);
  controller.speech = speakingSignal(controller);
  controller.local = createLocalSpeech(
    options.Recognition,
    options.lang,
    (localStatus) => controller.publish({ localStatus }),
    options.askOnDevice,
  );

  return {
    refresh: controller.local.refresh,
    toggle: () => toggle(controller),
    cancel: () => cancel(controller),
    dispose: () => dispose(controller),
  };
}

function publish(controller: Controller, patch: Partial<DictationSnapshot>) {
  if (controller.disposed) return;

  const { state } = controller;
  Object.assign(state, patch);

  if (!state.listening) {
    state.onDevice = state.localStatus === 'available';
    state.speaking = false;
  }

  controller.onChange({ ...state });
}

function toggle(controller: Controller) {
  const { session, local } = controller;

  if (session) {
    controller.stopping = true;
    controller.publish({ error: '' });
    session.stop();
    return;
  }

  begin(controller, local.onDevice());

  // Inside the click, so the browser may allow the download. Asking again catches a
  // status the first check missed (a quick click) or that changed (a finished download).
  local.installInBackground();
  void local.refresh().then(() => local.installInBackground());
}

/** Drops pending speech and any error, e.g. when the draft is sent or the user types. */
function cancel(controller: Controller) {
  const current = controller.session;

  controller.session = null;
  controller.speech.clear();
  current?.abort();
  controller.publish({ listening: false, error: '' });
}

/** Ends the controller for good: nothing it started may update the composer afterwards. */
function dispose(controller: Controller) {
  cancel(controller);
  controller.disposed = true;
}

type SpeakingSignal = { heard: () => void; clear: () => void };

/** Marks the user as speaking on each result, until words stop for a moment. */
function speakingSignal(controller: Controller): SpeakingSignal {
  let quiet: ReturnType<typeof setTimeout> | undefined;

  return {
    heard: () => {
      clearTimeout(quiet);
      if (!controller.state.speaking) controller.publish({ speaking: true });

      quiet = setTimeout(() => controller.publish({ speaking: false }), SPEAKING_HOLD_MS);
    },
    clear: () => clearTimeout(quiet),
  };
}

/** Starts one session; a local session the browser refuses continues in the speech service. */
function begin(controller: Controller, processLocally: boolean) {
  const { Recognition, lang, getDraft, setValue, local, publish, speech } = controller;
  let retryInCloud = false;

  controller.stopping = false;
  publish({ listening: true, onDevice: processLocally, error: '' });

  const current: DictationSession = startDictation({
    Recognition,
    lang,
    draft: getDraft(),
    processLocally,
    setValue,
    onError: (error) => publish({ error }),
    onSpeech: speech.heard,
    onLocalFailure: () => {
      retryInCloud = true;
      local.markFailed();
    },
    onEnd: () => {
      if (controller.session !== current) return;

      controller.session = null;
      controller.speech.clear();
      if (retryInCloud && !controller.stopping) begin(controller, false);
      else publish({ listening: false });
    },
  });

  controller.session = current;
}

export type DictationController = ReturnType<typeof createDictationController>;
