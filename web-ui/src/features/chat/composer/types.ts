import type { RefObject } from 'react';

import type { CatalogModel } from '@/features/models/models';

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

export type PromptCommandsOptions = Pick<PromptInputOptions, 'inputRef' | 'value'>;
