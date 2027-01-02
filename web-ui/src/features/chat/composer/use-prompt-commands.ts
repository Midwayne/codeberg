import type { usePromptInput } from './use-prompt-input';

import { useEffect, useId, useMemo, useRef, useState, type RefObject } from 'react';

import { commandQuery, matchCommands, type PromptCommand } from '@/features/chat/commands';
import { useCommands } from '@/features/chat/use-commands';

import { isComposingKey } from './prompt-keyboard';
import { MAX_HEIGHT } from './prompt-file-utils';

type PromptCommandsOptions = Pick<Parameters<typeof usePromptInput>[0], 'inputRef' | 'value'>;

export function usePromptCommands({ inputRef, value }: PromptCommandsOptions) {
  const [activeIndex, setActiveIndex] = useState(0);
  const [dismissed, setDismissed] = useState(false);
  const fallbackRef = useRef<HTMLTextAreaElement>(null);
  const ref = inputRef ?? fallbackRef;
  const fileRef = useRef<HTMLInputElement>(null);
  const helpId = useId();
  const commandId = useId();

  const commands = useCommands();
  const query = commandQuery(value);
  const [highlightQuery, setHighlightQuery] = useState(query);

  // Reset the highlight while rendering a new query, not one render later.
  if (query !== highlightQuery) {
    setHighlightQuery(query);
    setActiveIndex(0);
  }

  const matches = useMemo(() => (query === null ? [] : matchCommands(commands, query)), [commands, query]);
  const menuOpen = !dismissed && matches.length > 0;

  useEffect(() => {
    const el = ref.current;
    if (!el) return;

    resizePrompt(el);
  }, [value]);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;

    let width = 0;
    const observer = new ResizeObserver(([entry]) => {
      if (!entry || entry.contentRect.width === width) return;

      width = entry.contentRect.width;
      resizePrompt(el);
    });
    observer.observe(el);

    return () => observer.disconnect();
  }, [ref]);

  return { fileRef, setDismissed, ref, menuOpen, setActiveIndex, matches, activeIndex, commandId, commands, helpId };
}

function resizePrompt(element: HTMLTextAreaElement) {
  element.style.height = 'auto';
  element.style.height = `${Math.min(element.scrollHeight, MAX_HEIGHT)}px`;
}

type PromptKeyboardOptions = { setValue: Parameters<typeof usePromptInput>[0]['onValueChange'] } & {
  setDismissed: React.Dispatch<React.SetStateAction<boolean>>;
  ref: RefObject<HTMLTextAreaElement | null>;
  menuOpen: boolean;
  setActiveIndex: React.Dispatch<React.SetStateAction<number>>;
  matches: PromptCommand[];
  activeIndex: number;
  submit: () => void;
};

export function usePromptKeyboard({
  setValue,
  setDismissed,
  ref,
  menuOpen,
  setActiveIndex,
  matches,
  activeIndex,
  submit,
}: PromptKeyboardOptions) {
  const { accept } = createCommandAcceptance({ setValue, setDismissed, ref });

  function onKeyDown(e: React.KeyboardEvent<HTMLTextAreaElement>) {
    if (isComposingKey(e.nativeEvent)) return;
    if (menuOpen) {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        setActiveIndex((i) => (i + 1) % matches.length);
        return;
      }
      if (e.key === 'ArrowUp') {
        e.preventDefault();
        setActiveIndex((i) => (i - 1 + matches.length) % matches.length);
        return;
      }
      if ((e.key === 'Enter' && !e.shiftKey) || e.key === 'Tab') {
        e.preventDefault();
        const command = matches[Math.min(activeIndex, matches.length - 1)];
        if (command) accept(command);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        setDismissed(true);
        return;
      }
    }
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      submit();
    }
  }

  return { accept, onKeyDown };
}

type CommandAcceptanceOptions = Pick<
  Parameters<typeof usePromptKeyboard>[0],
  'setValue' | 'setDismissed' | 'ref'
>;

function createCommandAcceptance({ setValue, setDismissed, ref }: CommandAcceptanceOptions) {
  function accept(command: PromptCommand) {
    const next = `${command.trigger} `;
    setValue(next);
    setDismissed(true);
    requestAnimationFrame(() => {
      const el = ref.current;
      if (!el) return;
      el.focus();
      el.setSelectionRange(next.length, next.length);
    });
  }

  return { accept };
}
