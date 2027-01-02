import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';

import { clipboardImages, PromptInput } from './prompt-input';
import { createPromptSubmit, type usePromptInput } from './use-prompt-input';
import { PromptFiles } from './prompt-files';
import { PromptDictation } from './prompt-dictation';
import { PromptTextarea } from './prompt-textarea';
import { userEdit } from './use-dictation';

type PromptInputViewProps = ReturnType<typeof usePromptInput>;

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

  it('stops dictation for every edit that is not speech, such as typing or a chosen slash command', () => {
    const order: string[] = [];
    const edit = userEdit((value) => order.push(`set ${value}`), () => order.push('cancel'));

    edit('/review ');

    expect(order).toEqual(['cancel', 'set /review ']);
  });

  it('stops dictation when the user places the caret or presses a key, but not for a lone modifier', () => {
    const textareaFor = (listening: boolean) => {
      const state = { listening, cancelDictation: vi.fn(), onKeyDown: vi.fn() };
      const textarea = PromptTextarea({ state: state as unknown as PromptInputViewProps });

      return { state, props: textarea.props };
    };

    const clicked = textareaFor(true);
    clicked.props.onPointerDown();
    expect(clicked.state.cancelDictation).toHaveBeenCalledTimes(1);

    const keyed = textareaFor(true);
    keyed.props.onKeyDown({ key: 'Shift' });
    expect(keyed.state.cancelDictation).not.toHaveBeenCalled();
    keyed.props.onKeyDown({ key: 'ArrowLeft' });
    expect(keyed.state.cancelDictation).toHaveBeenCalledTimes(1);
    expect(keyed.state.onKeyDown).toHaveBeenCalledTimes(2);

    const idle = textareaFor(false);
    idle.props.onPointerDown();
    idle.props.onKeyDown({ key: 'a' });
    expect(idle.state.cancelDictation).not.toHaveBeenCalled();
  });
});
