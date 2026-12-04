import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';

import { clipboardImages, PromptInput } from './prompt-input';
import { createPromptSubmit } from './use-prompt-input';
import { PromptFiles } from './prompt-files';
import { dictationTitle, PromptDictation, PromptDictationStatus } from './prompt-dictation';
import { PromptTextarea } from './prompt-textarea';
import type { PromptInputViewProps } from './prompt-input';

describe('PromptInput attachments', () => {
  it('groups attachments behind a compact file count with named removal controls', () => {
    const state = { files: [
      { name: 'source.png', type: 'image/png' },
      { name: 'spec.pdf', type: 'application/pdf' },
      { name: 'diagram.png', type: 'image/png' },
    ], setFiles: vi.fn() } as unknown as PromptInputViewProps;
    const html = renderToStaticMarkup(<PromptFiles state={state} />);

    expect(html).toContain('<details');
    expect(html).toContain('3 files');
    expect(html).toContain('aria-label="Remove spec.pdf"');
    expect(html).toContain('diagram.png');
  });

  it('keeps an active composer available for queued follow-ups and steering, with a separate Stop action', () => {
    const html = renderToStaticMarkup(
      <PromptInput value="Focus on the watcher" onValueChange={() => undefined} inputs={['text', 'vision']}
        busy={true} onSend={() => undefined} onSteer={() => undefined} onStop={() => undefined} />,
    );

    expect(html).toContain('aria-label="Queue follow-up"');
    expect(html).toContain('aria-label="Steer now"');
    expect(html).toContain('aria-label="Stop response"');
    expect(html).toContain('Enter to queue');
    expect(html).toContain('Add a follow-up or steer the response');
    expect(html).not.toContain('disabled=""');
  });

  it('labels the composer and preserves a suggested question as an editable draft', () => {
    const html = renderToStaticMarkup(<PromptInput value="Where is the main entry point?" onValueChange={() => undefined} inputs={['text']} busy={false} onSend={() => undefined} onStop={() => undefined} />);
    expect(html).toContain('aria-label="Message"');
    expect(html).toContain('aria-describedby=');
    expect(html).toContain('Where is the main entry point?');
  });

  it('only offers media types declared by the selected chat model', () => {
    const render = (inputs: ('text' | 'vision' | 'audio' | 'video' | 'pdf')[]) =>
      renderToStaticMarkup(<PromptInput value="" onValueChange={() => undefined} inputs={inputs} busy={false} onSend={() => undefined} onStop={() => undefined} />);
    expect(render(['text'])).not.toContain('aria-label="Attach files"');
    const html = render(['text', 'vision', 'pdf']);
    expect(html).toContain('accept="image/*,application/pdf"');
    expect(html).toContain('aria-label="Attach files"');
    expect(html).not.toContain('audio/*');
    expect(html).not.toContain('video/*');
  });

  it('accepts pasted screenshots only when vision is selected, leaving other pastes alone', () => {
    const image = { type: 'image/png', name: 'Screenshot.png', size: 1200 } as File;
    const text = { type: 'text/plain', name: 'notes.txt' } as File;
    const pdf = { type: 'application/pdf', name: 'report.pdf' } as File;
    const clipboard = [text, image, pdf] as unknown as FileList;
    expect(clipboardImages(clipboard, ['text'])).toEqual([]);
    expect(clipboardImages(clipboard, ['text', 'pdf'])).toEqual([]);
    expect(clipboardImages(clipboard, ['text', 'vision'])).toEqual([image]);
    expect(clipboardImages([] as unknown as FileList, ['text', 'vision'])).toEqual([]);
  });

  it('submits queued and steering drafts with their attachments and clears only the accepted draft', () => {
    vi.stubGlobal('DataTransfer', class {
      files: File[] = [];
      items = { add: (file: File) => this.files.push(file) };
    });
    const file = { name: 'diagram.png', type: 'image/png' } as File;
    const send = vi.fn();
    const steer = vi.fn();
    const clear = vi.fn();
    const cancelDictation = vi.fn();
    const state = { cancelDictation, value: '  Follow up  ', files: [file], disabled: false, onSend: send, onSteer: steer,
      diagram: false, setDiagram: vi.fn(), setValue: clear, setFiles: vi.fn(), setFileError: vi.fn(), fileRef: { current: null }, setDismissed: vi.fn() };

    try {
      const actions = createPromptSubmit(state);
      actions.submit();
      actions.steer?.();

      expect(send).toHaveBeenCalledWith('Follow up', [file], { diagram: false });
      expect(steer).toHaveBeenCalledWith('Follow up', [file], { diagram: false });
      expect(clear).toHaveBeenCalledWith('');
      expect(cancelDictation).toHaveBeenCalledTimes(2);

      createPromptSubmit({ ...state, disabled: true }).submit();
      expect(send).toHaveBeenCalledTimes(1);

      // A diagram request goes with this message only; the toggle turns off once it is sent.
      const setDiagram = vi.fn();
      createPromptSubmit({ ...state, diagram: true, setDiagram }).submit();
      expect(send).toHaveBeenLastCalledWith('Follow up', [file], { diagram: true });
      expect(setDiagram).toHaveBeenCalledWith(false);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it('offers dictation only where the browser supports it and shows when it is listening', () => {
    const render = (dictationSupported: boolean, listening: boolean) => renderToStaticMarkup(
      <PromptDictation state={{ dictationSupported, listening, disabled: false } as PromptInputViewProps} />,
    );

    expect(render(false, false)).toBe('');
    expect(render(true, false)).toContain('aria-label="Dictate"');
    expect(render(true, true)).toContain('aria-label="Stop dictation"');
    expect(render(true, true)).toContain('aria-pressed="true"');
  });

  it('tells the user whether dictation stays on the device', () => {
    const title = (dictationOnDevice: boolean, dictationDownloading: boolean) =>
      dictationTitle({ listening: false, dictationOnDevice, dictationDownloading });

    expect(title(true, false)).toContain('on this device');
    expect(title(false, true)).toContain('until the on-device model downloads');
    expect(title(false, false)).toContain('browser speech service');
    expect(title(false, false)).not.toContain('on-device');
  });

  it('stops dictation when the user types, so late speech cannot overwrite the edit', () => {
    const typing = (listening: boolean) => {
      const state = { listening, cancelDictation: vi.fn(), setValue: vi.fn(), setDismissed: vi.fn() };
      const textarea = PromptTextarea({ state: state as unknown as PromptInputViewProps });

      textarea.props.onChange({ target: { value: 'Fix the bug in parser' } });

      return state;
    };

    const dictating = typing(true);
    expect(dictating.cancelDictation).toHaveBeenCalled();
    expect(dictating.setValue).toHaveBeenCalledWith('Fix the bug in parser');

    expect(typing(false).cancelDictation).not.toHaveBeenCalled();
  });

  it('tells touch users where the audio goes while listening, and only on touch screens', () => {
    const render = (listening: boolean, dictationOnDevice: boolean) => renderToStaticMarkup(
      <PromptDictationStatus state={{ dictationSupported: true, listening, dictationOnDevice } as PromptInputViewProps} />,
    );

    expect(render(true, true)).toContain('Listening · on this device');
    expect(render(true, false)).toContain('Listening · browser speech service');
    expect(render(false, true)).toBe('');
    expect(render(true, true)).toContain('hidden');
    expect(render(true, true)).toContain('pointer-coarse:block');
  });
});
