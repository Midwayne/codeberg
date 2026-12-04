import type { LanguageModel } from 'ai';

import { fromAiSdk } from '../../core/generator.js';
import { CHAT_TITLE_SYSTEM } from '../../core/prompts/chat-title.js';
import { titleFromReply, titleTranscript } from '../../core/title.js';
import type { ReasoningEffort } from '../../core/types.js';
import type { ChatTitler } from '../runs/titling.js';
import { themeEffort } from '../themes/service.js';
import type { ModelSettingsStore } from './settings.js';

/* A title is a few words; reasoning models also need room to think first. */
const TITLE_OUTPUT_TOKENS = 64;
const REASONING_TITLE_OUTPUT_TOKENS = 2_048;

/* A title that is not ready by then is skipped, so it never holds a finished reply back for long. */
const TITLE_TIMEOUT_MS = 20_000;

/* The opening of the conversation names it; the rest only costs tokens. */
const TITLE_TRANSCRIPT_CHARS = 4_000;

/**
 * Titles chats on the history summarizer when one is chosen in Models (usually
 * the cheaper model), otherwise on the chat's own model, at its lowest effort.
 */
export function createChatTitler(
  settings: Pick<ModelSettingsStore, 'current'>,
  resolveModel: (spec: string) => LanguageModel,
  transformModel?: (model: LanguageModel, key: string, spec: string) => LanguageModel,
): ChatTitler {
  return async (messages, selection, signal) => {
    const chosen = selection.summary ?? selection;
    const { models } = await settings.current();
    const efforts = models.find((entry) => entry.key === chosen.key)?.efforts;

    const model = resolveModel(chosen.model);
    const tracked = transformModel ? transformModel(model, chosen.key, chosen.model) : model;

    const reply = await fromAiSdk(tracked, themeEffort(efforts), chosen.model).generate({
      system: CHAT_TITLE_SYSTEM,
      prompt: titleTranscript(messages).slice(0, TITLE_TRANSCRIPT_CHARS),
      maxOutputTokens: titleOutputTokens(efforts),
      requireComplete: true,
      completeWithinMs: TITLE_TIMEOUT_MS,
      abortSignal: signal,
    });

    return titleFromReply(reply);
  };
}

function titleOutputTokens(efforts: readonly ReasoningEffort[] | undefined): number {
  const reasons = efforts?.some((effort) => effort !== 'provider-default') ?? false;

  return reasons ? REASONING_TITLE_OUTPUT_TOKENS : TITLE_OUTPUT_TOKENS;
}
