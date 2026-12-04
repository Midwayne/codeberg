import { describe, expect, it, vi } from 'vitest';

import { createDictationController, SPEAKING_HOLD_MS, type DictationSnapshot } from './dictation-controller';
import type { SpeechRecognitionLike } from './dictation';
import { canAskOnDevice, type LocalSpeechStatus } from './local-speech';

/** Lets pending promise callbacks (model checks and downloads) run. */
const settle = () => new Promise((resolve) => setTimeout(resolve));

type Install = { resolve: (installed: boolean) => void };

/** A recognizer with on-device support whose model starts in `status`. */
function fakeBrowser(status: LocalSpeechStatus | null) {
  const sessions: FakeRecognition[] = [];
  let refuse = false;
  const installs: Install[] = [];

  class FakeRecognition implements SpeechRecognitionLike {
    lang = '';
    continuous = false;
    interimResults = false;
    processLocally?: boolean;
    onresult: SpeechRecognitionLike['onresult'] = null;
    onerror: SpeechRecognitionLike['onerror'] = null;
    onend: SpeechRecognitionLike['onend'] = null;
    start = vi.fn(() => {
      if (refuse) throw new Error('NotAllowedError');
    });

    stop = vi.fn(() => this.onend?.());
    abort = vi.fn(() => this.onend?.());

    constructor() {
      sessions.push(this);
    }
  }

  // Mirrors a real browser: the model reports 'downloading' while installing, then 'available'.
  let current = status;
  const available = vi.fn(async () => current as LocalSpeechStatus);
  const install = vi.fn(() => {
    current = 'downloading';

    return new Promise<boolean>((resolve) =>
      installs.push({
        resolve: (installed) => {
          current = installed ? 'available' : 'downloadable';
          resolve(installed);
        },
      }),
    );
  });
  const setStatus = (next: LocalSpeechStatus) => (current = next);
  if (status) Object.assign(FakeRecognition, { available, install });

  function session(index: number) {
    const found = sessions[index];
    if (!found) throw new Error(`No dictation session ${index}`);

    return found;
  }

  const refuseStart = () => (refuse = true);

  return { FakeRecognition, sessions, session, installs, available, install, setStatus, refuseStart };
}

async function controllerFor(
  status: LocalSpeechStatus | null,
  askOnDevice = true,
  refresh = true,
  localFailures = new Set<string>(),
) {
  const browser = fakeBrowser(status);
  const snapshots: DictationSnapshot[] = [];
  const setValue = vi.fn();
  const controller = createDictationController({
    Recognition: browser.FakeRecognition,
    lang: 'en-US',
    getDraft: () => 'Explain',
    setValue,
    onChange: (snapshot) => snapshots.push(snapshot),
    askOnDevice,
    localFailures,
  });

  if (refresh) await controller.refresh();

  return { ...browser, controller, setValue, snapshots, latest: () => snapshots.at(-1) };
}

describe('dictation controller', () => {
  it('keeps audio on the device when the local model is installed', async () => {
    const { controller, session, install, available, latest } = await controllerFor('available');

    expect(available).toHaveBeenCalledWith({ langs: ['en-US'], processLocally: true });

    controller.toggle();

    expect(session(0).processLocally).toBe(true);
    expect(install).not.toHaveBeenCalled();
    expect(latest()?.listening).toBe(true);
  });

  it('dictates through the speech service while the model downloads, then switches to local', async () => {
    const { controller, session, installs, install } = await controllerFor('downloadable');

    controller.toggle();

    expect(session(0).processLocally).toBeUndefined();
    expect(session(0).start).toHaveBeenCalled();
    expect(install).toHaveBeenCalledWith({ langs: ['en-US'], processLocally: true });

    // A second click stops this session; it does not start another download.
    controller.toggle();
    expect(install).toHaveBeenCalledTimes(1);

    installs[0]?.resolve(true);
    await settle();

    controller.toggle();
    expect(session(1).processLocally).toBe(true);
  });

  it('retries in the speech service without an error when the local model refuses the session', async () => {
    const { controller, sessions, session, latest } = await controllerFor('available');

    controller.toggle();
    session(0).onerror?.({ error: 'language-not-supported' });
    session(0).onend?.();

    expect(sessions).toHaveLength(2);
    expect(session(1).processLocally).toBeUndefined();
    expect(latest()).toMatchObject({ listening: true, error: '' });
  });

  it('uses the speech service in browsers without on-device support', async () => {
    const { controller, session, latest } = await controllerFor(null);

    controller.toggle();

    expect(session(0).processLocally).toBeUndefined();
    expect(latest()?.listening).toBe(true);
  });

  it('cancels without retrying, so a sent draft is not refilled', async () => {
    const { controller, sessions, session, setValue, latest } = await controllerFor('available');

    controller.toggle();
    controller.cancel();
    session(0).onresult?.({ results: [Object.assign([{ transcript: 'late' }], { isFinal: true })] });

    expect(session(0).abort).toHaveBeenCalled();
    expect(sessions).toHaveLength(1);
    expect(setValue).not.toHaveBeenCalled();
    expect(latest()?.listening).toBe(false);
  });

  it('only asks official Chrome and Edge about on-device speech, since unbranded Chromium crashes on it', async () => {
    const brands = (...names: string[]) => ({ navigator: { userAgentData: { brands: names.map((brand) => ({ brand })) } } });

    expect(canAskOnDevice(brands('Chromium', 'Google Chrome'))).toBe(true);
    expect(canAskOnDevice(brands('Chromium', 'Microsoft Edge'))).toBe(true);
    expect(canAskOnDevice(brands('Chromium', 'Not=A?Brand'))).toBe(false);
    expect(canAskOnDevice({ navigator: {} })).toBe(false);

    const { controller, session, available, install } = await controllerFor('downloadable', false);
    controller.toggle();

    expect(available).not.toHaveBeenCalled();
    expect(install).not.toHaveBeenCalled();
    expect(session(0).processLocally).toBeUndefined();
  });

  it('marks the user as speaking while words arrive and settles after a quiet moment', async () => {
    vi.useFakeTimers();

    try {
      const { controller, session, latest } = await controllerFor(null);
      const say = (transcript: string) =>
        session(0).onresult?.({ results: [Object.assign([{ transcript }], { isFinal: false })] });

      controller.toggle();
      expect(latest()?.speaking).toBe(false);

      say('where');
      expect(latest()?.speaking).toBe(true);

      vi.advanceTimersByTime(SPEAKING_HOLD_MS - 100);
      say('where is');
      vi.advanceTimersByTime(SPEAKING_HOLD_MS - 100);
      expect(latest()?.speaking).toBe(true);

      vi.advanceTimersByTime(100);
      expect(latest()?.speaking).toBe(false);

      say('where is it');
      controller.toggle();
      expect(latest()).toMatchObject({ listening: false, speaking: false });
    } finally {
      vi.useRealTimers();
    }
  });

  it('starts the download when the mic is clicked before the first model check finishes', async () => {
    const { controller, session, install } = await controllerFor('downloadable', true, false);

    controller.toggle();
    expect(session(0).start).toHaveBeenCalled();

    await vi.waitFor(() => expect(install).toHaveBeenCalledTimes(1));
  });

  it('notices a download that finished elsewhere when the mic is next clicked', async () => {
    const { controller, session, setStatus } = await controllerFor('downloading');

    setStatus('available');
    controller.toggle();
    expect(session(0).processLocally).toBeUndefined();

    controller.toggle();
    await settle();

    controller.toggle();
    expect(session(1).processLocally).toBe(true);
  });

  it('clears the error and the speaking timer on cancel, and stays silent once disposed', async () => {
    vi.useFakeTimers();

    try {
      const { controller, session, snapshots, latest } = await controllerFor('available');

      controller.toggle();
      session(0).onerror?.({ error: 'network' });
      session(0).onresult?.({ results: [Object.assign([{ transcript: 'hi' }], { isFinal: false })] });
      expect(latest()?.speaking).toBe(true);
      expect(latest()?.error).not.toBe('');

      controller.cancel();
      expect(latest()).toMatchObject({ listening: false, speaking: false, error: '' });

      // Neither the speaking timer nor a late model check may update a disposed controller.
      controller.dispose();
      const published = snapshots.length;

      vi.advanceTimersByTime(SPEAKING_HOLD_MS * 2);
      await controller.refresh();

      expect(snapshots).toHaveLength(published);
    } finally {
      vi.useRealTimers();
    }
  });

  it('does not restart in the cloud when the user stopped a local session that then failed', async () => {
    const { controller, session, sessions, latest } = await controllerFor('available');

    controller.toggle();
    session(0).stop.mockImplementation(() => undefined);
    controller.toggle();

    session(0).onerror?.({ error: 'language-not-supported' });
    session(0).onend?.();

    expect(sessions).toHaveLength(1);
    expect(latest()?.listening).toBe(false);
  });

  it('stops listening with an error when the browser refuses to start', async () => {
    const { controller, refuseStart, latest } = await controllerFor(null);

    refuseStart();
    controller.toggle();
    await vi.waitFor(() => expect(latest()?.listening).toBe(false));

    expect(latest()?.error).not.toBe('');
  });

  it('retries a refused download on the next click, never outside one', async () => {
    const { controller, installs, install } = await controllerFor('downloadable');

    controller.toggle();
    installs[0]?.resolve(false);
    await settle();
    controller.toggle();
    await settle();

    expect(install).toHaveBeenCalledTimes(1);

    controller.toggle();
    expect(install).toHaveBeenCalledTimes(2);
  });

  it('remembers a refused local model for the whole page, not one chat', async () => {
    const failures = new Set<string>();
    const first = await controllerFor('available', true, true, failures);

    first.controller.toggle();
    first.session(0).onerror?.({ error: 'language-not-supported' });
    first.session(0).onend?.();

    const next = await controllerFor('available', true, true, failures);
    next.controller.toggle();

    expect(next.session(0).processLocally).toBeUndefined();
    expect(next.sessions).toHaveLength(1);
  });

  it('does nothing on cancel when there is nothing to stop, since every keystroke cancels', async () => {
    const { controller, snapshots } = await controllerFor(null);
    const published = snapshots.length;

    controller.cancel();
    controller.cancel();

    expect(snapshots).toHaveLength(published);
  });
});
