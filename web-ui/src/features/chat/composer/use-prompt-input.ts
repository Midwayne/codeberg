import { useEffect, useState, type RefObject } from 'react';

import type { CatalogModel } from '@/features/models/models';

import { usePromptCommands, usePromptKeyboard } from './use-prompt-commands';
import { inputFor } from './prompt-file-utils';
import { useDictation, useFollowDictation, userEdit } from './use-dictation';

/** Per-message choices sent with the text, such as the Diagram toggle. */
export type PromptSendOptions = { diagram?: boolean };

export type PromptInputOptions = {
  value: string;
  onValueChange: (value: string) => void;
  inputRef?: RefObject<HTMLTextAreaElement | null>;
  busy: boolean;
  disabled?: boolean;
  inputs: CatalogModel['inputs'];
  /** Offer the Diagram toggle: the canvas is enabled for this project. */
  diagrams?: boolean;
  onSend: (text: string, files: FileList, options?: PromptSendOptions) => void;
  onSteer?: (text: string, files: FileList, options?: PromptSendOptions) => void;
  onStop: () => void;
};

export function usePromptInput({
  value,
  onValueChange: setValue,
  inputRef,
  busy,
  disabled = false,
  inputs,
  diagrams = false,
  onSend,
  onSteer,
  onStop,
}: PromptInputOptions) {
  const files = usePromptFiles({ inputs });
  // Off by default and after every send, so only the turns that ask pay for the canvas.
  const [diagram, setDiagram] = useState(false);
  const commands = usePromptCommands({ inputRef, value });
  const dictation = useDictation({ value, setValue, disabled });
  useFollowDictation(commands.ref, value, dictation.listening);

  // Speech writes through `setValue`; every other change goes through `editValue` and stops dictation.
  const editValue = userEdit(setValue, dictation.cancelDictation);

  const { submit, steer } = createPromptSubmit({
    ...files,
    value,
    diagram: diagrams && diagram,
    setDiagram,
    disabled,
    onSend,
    onSteer,
    setValue,
    fileRef: commands.fileRef,
    setDismissed: commands.setDismissed,
    cancelDictation: dictation.cancelDictation,
  });
  const keyboard = usePromptKeyboard({ ...commands, setValue: editValue, submit });

  return { ...files, ...commands, ...keyboard, value, setValue: editValue, inputs, busy, disabled, onStop, submit, steer,
    diagrams, diagram, setDiagram, ...dictation };
}

type PromptFilesOptions = Pick<Parameters<typeof usePromptInput>[0], 'inputs'>;

function usePromptFiles({ inputs }: PromptFilesOptions) {
  const [files, setFiles] = useState<File[]>([]);

  const [fileError, setFileError] = useState('');

  useEffect(() => {
    setFiles((current) => {
      const supported = current.filter((file) => {
        const input = inputFor(file);
        return input && inputs.includes(input);
      });
      return supported.length === current.length ? current : supported;
    });
  }, [inputs]);

  const acceptedTypes = [
    inputs.includes('vision') && 'image/*',
    inputs.includes('audio') && 'audio/*',
    inputs.includes('video') && 'video/*',
    inputs.includes('pdf') && 'application/pdf',
  ]
    .filter(Boolean)
    .join(',');

  return { files, setFiles, setFileError, fileError, acceptedTypes };
}

type PromptSubmitOptions = Pick<
  Parameters<typeof usePromptInput>[0],
  'value' | 'disabled' | 'onSend' | 'onSteer'
> & {
  files: File[];
  diagram: boolean;
  setDiagram: (value: boolean) => void;
  setValue: Parameters<typeof usePromptInput>[0]['onValueChange'];
  setFiles: React.Dispatch<React.SetStateAction<File[]>>;
  setFileError: React.Dispatch<React.SetStateAction<string>>;
  fileRef: RefObject<HTMLInputElement | null>;
  setDismissed: React.Dispatch<React.SetStateAction<boolean>>;
  /** Stops dictation so late speech results cannot refill the sent draft. */
  cancelDictation?: () => void;
};

export function createPromptSubmit({
  value,
  files,
  diagram,
  setDiagram,
  disabled,
  onSend,
  onSteer,
  setValue,
  setFiles,
  setFileError,
  fileRef,
  setDismissed,
  cancelDictation,
}: PromptSubmitOptions) {
  function sendWith(send: PromptInputOptions['onSend']) {
    const text = value.trim();
    if ((!text && !files.length) || disabled) return;

    cancelDictation?.();

    const transfer = new DataTransfer();
    for (const file of files) transfer.items.add(file);

    send(text, transfer.files, { diagram });

    setValue('');
    setFiles([]);
    setDiagram(false);
    setFileError('');
    if (fileRef.current) fileRef.current.value = '';
    setDismissed(false);
  }

  return { submit: () => sendWith(onSend), steer: onSteer ? () => sendWith(onSteer) : undefined };
}
