import { describe, expect, it, vi } from 'vitest';

import { createLocalSpeech, type LocalSpeechStatus } from './local-speech';
import type { SpeechRecognitionConstructor } from './dictation';

function recognizerWith(answer: LocalSpeechStatus) {
  const finish: ((installed: boolean) => void)[] = [];
  const Recognition = Object.assign(class {}, {
    available: vi.fn(async () => answer),
    install: vi.fn(() => new Promise<boolean>((resolve) => finish.push(resolve))),
  });

  return { Recognition: Recognition as unknown as SpeechRecognitionConstructor, finish };
}

describe('local speech', () => {
  it('keeps reporting a running download even when the browser still says downloadable', async () => {
    const { Recognition } = recognizerWith('downloadable');
    const onChange = vi.fn();
    const local = createLocalSpeech(Recognition, 'en-US', { onChange, askOnDevice: true, failures: new Set() });

    await local.refresh();
    local.installInBackground();
    await local.refresh();

    expect(onChange).toHaveBeenLastCalledWith('downloading');
  });

  it('tries the download in the click when the first check has not returned yet', async () => {
    const { Recognition, finish } = recognizerWith('downloadable');
    const local = createLocalSpeech(Recognition, 'en-US', { askOnDevice: true, failures: new Set() });

    local.installInBackground();
    finish[0]?.(true);
    await new Promise((resolve) => setTimeout(resolve));

    expect(local.onDevice()).toBe(true);
  });
});
