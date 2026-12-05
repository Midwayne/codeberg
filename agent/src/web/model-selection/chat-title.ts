import type { LanguageModel } from 'ai';

import { fromAiSdk } from '../../core/generator.js';
import { IncompleteSummaryError } from '../../core/context-errors.js';
import { CHAT_TITLE_SYSTEM } from '../../core/prompts/chat-title.js';
import { titleFromReply, titleTranscript } from '../../core/title.js';
import { REASONING_EFFORTS, type ReasoningEffort } from '../../core/types.js';
import type { ChatTitler } from '../runs/titling.js';
import type { ModelSettingsStore } from './settings.js';

/* A title is a few words; reasoning models also need room to think first. */
const TITLE_OUTPUT_TOKENS = 64;
const REASONING_TITLE_OUTPUT_TOKENS = 2_048;

/* A title that is not ready by then is skipped, so it never holds a finished reply back for long. */
const TITLE_TIMEOUT_MS = 20_000;

/* A few questions name the chat; more only costs tokens. */
const TITLE_TRANSCRIPT_CHARS = 1_200;

/**
 * Titles chats on the history summarizer when one is chosen in Models (usually
 * the cheaper model), otherwise on the chat's own model, always at the lowest
 * effort the model lists, whatever effort Summaries or the chat uses.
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

    // A title is a few words: more reasoning only spends the small output budget on thinking.
    const generator = fromAiSdk(tracked, titleEffort(efforts), chosen.model);

    // Both attempts share one time limit.
    const deadline = Date.now() + TITLE_TIMEOUT_MS;

    const ask = (maxOutputTokens: number) => generator.generate({
      system: CHAT_TITLE_SYSTEM,
      prompt: titleTranscript(messages).slice(0, TITLE_TRANSCRIPT_CHARS),
      maxOutputTokens,
      requireComplete: true,
      completeWithinMs: remaining(deadline),
      abortSignal: signal,
    });

    return titleFromReply(await withRoomToThink(ask, titleOutputTokens(efforts)));
  };
}

/* A model that reasons without listing effort levels can spend a small budget thinking; retry once with room. */
async function withRoomToThink(ask: (tokens: number) => Promise<string>, budget: number): Promise<string> {
  try {
    return await ask(budget);
  } catch (error) {
    if (!(error instanceof IncompleteSummaryError) || budget >= REASONING_TITLE_OUTPUT_TOKENS) throw error;

    return ask(REASONING_TITLE_OUTPUT_TOKENS);
  }
}

function remaining(deadline: number): number {
  const left = deadline - Date.now();
  if (left <= 0) throw new DOMException('chat title timed out', 'TimeoutError');

  return left;
}

/**
 * The lowest effort the model lists, never the provider default when the model
 * offers any level: a default can mean full reasoning. A model that lists no
 * levels has no reasoning setting, so it keeps the default.
 */
export function titleEffort(efforts: readonly ReasoningEffort[] | undefined): ReasoningEffort {
  return REASONING_EFFORTS.find((effort) => effort !== 'provider-default' && efforts?.includes(effort)) ?? 'provider-default';
}

function titleOutputTokens(efforts: readonly ReasoningEffort[] | undefined): number {
  const reasons = efforts?.some((effort) => effort !== 'provider-default') ?? false;

  return reasons ? REASONING_TITLE_OUTPUT_TOKENS : TITLE_OUTPUT_TOKENS;
}
