import type { SpeechRecognitionConstructor } from './dictation';

/** On-device model state for one language, as the Web Speech API reports it. */
export type LocalSpeechStatus = 'unavailable' | 'downloadable' | 'downloading' | 'available';

type BrowserSpeechOptions = { langs: string[]; processLocally: boolean };

type OnDeviceRecognition = SpeechRecognitionConstructor & {
  available?: (options: BrowserSpeechOptions) => Promise<LocalSpeechStatus>;
  install?: (options: BrowserSpeechOptions) => Promise<boolean>;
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

/** Languages whose on-device model refused a session; shared by every composer on the page. */
const PAGE_FAILURES = new Set<string>();

export type LocalSpeechSettings = {
  onChange?: (status: LocalSpeechStatus) => void;
  askOnDevice?: boolean;
  /** Where refused languages are remembered; the whole page by default. */
  failures?: Set<string>;
};

type LocalState = {
  recognizer: OnDeviceRecognition;
  lang: string;
  options: BrowserSpeechOptions;
  askOnDevice: boolean;
  failures: Set<string>;
  onChange: (status: LocalSpeechStatus) => void;
  status: LocalSpeechStatus;
  /** The first model check has returned. */
  checked: boolean;
  installing: boolean;
};

/**
 * Tracks whether dictation can stay on this device. Browsers without on-device
 * support (Safari, older Chrome) stay `unavailable`, so dictation uses the
 * browser's own speech service. A model download never blocks dictation.
 */
export function createLocalSpeech(Recognition: SpeechRecognitionConstructor, lang: string, settings: LocalSpeechSettings = {}) {
  const local: LocalState = {
    recognizer: Recognition as OnDeviceRecognition,
    lang,
    options: { langs: [lang], processLocally: true },
    askOnDevice: settings.askOnDevice ?? canAskOnDevice(),
    failures: settings.failures ?? PAGE_FAILURES,
    onChange: settings.onChange ?? (() => undefined),
    status: 'unavailable',
    checked: false,
    installing: false,
  };

  return {
    refresh: () => refresh(local),
    installInBackground: () => installInBackground(local),
    markFailed: () => {
      local.failures.add(lang);
      update(local, 'unavailable');
    },
    onDevice: () => local.status === 'available',
  };
}

function update(local: LocalState, next: LocalSpeechStatus) {
  local.status = local.failures.has(local.lang) ? 'unavailable' : next;
  local.onChange(local.status);
}

/** Asks the browser for the model's state; cheap and needs no microphone permission. */
async function refresh(local: LocalState) {
  const { askOnDevice, recognizer, failures, lang, options } = local;
  if (!askOnDevice || !recognizer.available || failures.has(lang)) return local.status;

  const answer = await settle(recognizer.available(options));

  local.checked = true;

  // The browser may still say "downloadable" just after our download began.
  update(local, local.installing ? 'downloading' : answer);

  return local.status;
}

/**
 * Starts the model download without waiting for it. Call it only inside a click:
 * browsers may refuse it later. Before the first check returns, it tries anyway;
 * after a refused download the status is checked again, so the next click retries.
 */
function installInBackground(local: LocalState) {
  const worthTrying = local.status === 'downloadable' || !local.checked;
  const blocked = !local.askOnDevice || !local.recognizer.install || local.failures.has(local.lang);
  if (blocked || local.installing || !worthTrying) return;

  local.installing = true;
  update(local, 'downloading');

  void download(local.recognizer, local.options).then((next) => {
    local.installing = false;

    // After a refused download, ask again (no download here) so the next click can retry.
    if (next === 'available') update(local, next);
    else void refresh(local);
  });
}

/** Installs the model; reports where it ended, `available` or `unavailable`. */
function download(recognizer: OnDeviceRecognition, options: BrowserSpeechOptions) {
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
