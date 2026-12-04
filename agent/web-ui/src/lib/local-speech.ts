import type { SpeechRecognitionConstructor } from './dictation';

/** On-device model state for one language, as the Web Speech API reports it. */
export type LocalSpeechStatus = 'unavailable' | 'downloadable' | 'downloading' | 'available';

type LocalSpeechOptions = { langs: string[]; processLocally: boolean };

type OnDeviceRecognition = SpeechRecognitionConstructor & {
  available?: (options: LocalSpeechOptions) => Promise<LocalSpeechStatus>;
  install?: (options: LocalSpeechOptions) => Promise<boolean>;
};

type BrandScope = { navigator?: { userAgentData?: { brands?: { brand: string }[] } } };

/** Browsers whose on-device speech API is known to work. */
const ON_DEVICE_BRANDS = new Set(['Google Chrome', 'Microsoft Edge']);

/**
 * Whether to ask the browser about on-device speech at all. Unbranded Chromium
 * builds lack the speech components and crash the tab on `available()`, so only
 * official Chrome and Edge are asked; other browsers use their normal recognition.
 */
export function canAskOnDevice(scope: object = globalThis): boolean {
  const brands = (scope as BrandScope).navigator?.userAgentData?.brands ?? [];

  return brands.some(({ brand }) => ON_DEVICE_BRANDS.has(brand));
}

/**
 * Tracks whether dictation can stay on this device. Browsers without on-device
 * support (Safari, older Chrome) stay `unavailable`, so dictation uses the
 * browser's own speech service. A model download never blocks dictation.
 */
export function createLocalSpeech(
  Recognition: SpeechRecognitionConstructor,
  lang: string,
  onChange: (status: LocalSpeechStatus) => void = () => undefined,
  askOnDevice = canAskOnDevice(),
) {
  const recognizer = Recognition as OnDeviceRecognition;
  const options = { langs: [lang], processLocally: true };
  let status: LocalSpeechStatus = 'unavailable';
  let failed = false;
  let installing = false;

  function update(next: LocalSpeechStatus) {
    status = failed ? 'unavailable' : next;
    onChange(status);
  }

  /** Asks the browser for the model's state; cheap and needs no microphone permission. */
  async function refresh() {
    if (!askOnDevice || !recognizer.available || failed) return status;

    const next = await settle(recognizer.available(options));

    // The browser may still say "downloadable" just after our download began.
    update(installing ? 'downloading' : next);

    return status;
  }

  /** Starts the model download without waiting for it; call it from a click, which browsers may require. */
  function installInBackground() {
    if (!askOnDevice || !recognizer.install || installing || status !== 'downloadable') return;

    installing = true;
    update('downloading');

    void download(recognizer, options).then((next) => {
      installing = false;
      update(next);
    });
  }

  /** The browser refused a local session; use its speech service for the rest of this page. */
  function markFailed() {
    failed = true;
    update('unavailable');
  }

  return { refresh, installInBackground, markFailed, onDevice: () => status === 'available' };
}

/** Installs the model; reports where it ended, `available` or `unavailable`. */
function download(recognizer: OnDeviceRecognition, options: LocalSpeechOptions) {
  const installed = recognizer.install?.(options) ?? Promise.resolve(false);

  return settle(installed.then((ok) => (ok ? 'available' : 'unavailable')));
}

/** The browser's answer, or `unavailable` when asking fails. */
async function settle(answer: Promise<LocalSpeechStatus>): Promise<LocalSpeechStatus> {
  try {
    return await answer;
  } catch {
    return 'unavailable';
  }
}

export type LocalSpeech = ReturnType<typeof createLocalSpeech>;
