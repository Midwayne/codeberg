import type { SearchRuns } from './runs/manager.js';
import { submitSearch } from './runs/routes.js';
import { sameOrigin } from './http.js';
import { validChatId, withCanvasChat } from '../core/canvas/context.js';
import type { IncomingMessage, ServerResponse } from 'node:http';

import type { CatalogModel, ModelInput, ModelSelection, ModelSettings } from '../core/model-types.js';
import { readJson, sendText } from './http.js';
import { NoAvailableProviders } from './model-selection/catalog.js';
import type { ModelSettingsStore } from './model-selection/settings.js';
import { formatWebTitle } from './title.js';
import type { DecisionModel } from '../core/decisions/types.js';
import type { ModelPricing } from '../core/usage.js';
import type { ModelOverrides } from '../providers/overrides.js';
import { resolveOverrides } from './model-selection/overrides.js';
import { errorMessage } from '../core/errors.js';
import { summaryModel, type SummaryModel } from './model-selection/summary.js';
import { diagramRequested } from '../core/canvas/request.js';
import { subagentChoice, type SubagentChoice } from './model-selection/subagents.js';
import { chatModelChoice } from './model-selection/chat-model.js';

/** A model choice bound to one chat request. */
export type ResolvedModelSelection = ModelSelection & {
  model: string; contextWindow: number; overrides?: ModelOverrides; inputs?: ModelInput[]; decisionModel?: DecisionModel | null;
  /** History summarizer chosen in Models; absent summarizes on the chat model. */
  summary?: SummaryModel;
  /** The subagent switch and model chosen in Models. */
  subagents?: SubagentChoice;
  /** The chat model's rates, resolved with the selection so usage need not reload the catalog. */
  pricing?: ModelPricing;
  /** The newest message asked for a diagram; only then does the agent get the canvas tools. */
  diagrams?: true;
};

export type ChatResponder = (
  res: ServerResponse,
  messages: unknown[],
  selected?: ResolvedModelSelection,
) => Promise<void>;

export async function routeChat(
  req: IncomingMessage,
  res: ServerResponse,
  modelSettings: ModelSettingsStore | undefined,
  respond: ChatResponder,
  runs?: SearchRuns,
): Promise<void> {
  if (!sameOrigin(req)) return sendText(res, 403, 'cross-origin chats are not allowed');

  const body = await readJson(req);
  if (body?.id !== undefined) {
    try {
      validChatId(body.id);
    } catch {
      return sendText(res, 400, 'invalid chat id');
    }
  }

  const messages = Array.isArray(body?.messages) ? body.messages : [];
  const settings = await modelSettings?.current();

  // A chat's own model choice wins over the default from Models.
  const chat = settings && chatModelChoice(body?.model, settings.chat, settings.models);
  const selected = chat && settings?.models.find((entry) => entry.key === chat.key);
  const error = validateChatFiles(messages, selected?.inputs ?? ['text']);
  if (error) return sendText(res, 400, error);

  let overrides: { overrides?: ModelOverrides };
  try {
    overrides = await overridesChoice(selected?.overrides);
  } catch (failure) {
    return sendText(res, 400, errorMessage(failure));
  }

  const selection = selected && settings && chat
    ? { ...chat, model: selected.model, contextWindow: selected.contextWindow, inputs: selected.inputs,
      ...overrides,
      ...(selected.pricing ? { pricing: selected.pricing } : {}),
      decisionModel: settings.decisionModels?.find((item) => item.key === settings.decisions) ?? null,
      ...summaryChoice(settings), subagents: subagentChoice(settings),
      ...(diagramRequested(messages) ? { diagrams: true as const } : {}) }
    : undefined;

  await withCanvasChat(body?.id, () => runs
    ? submitSearch(res, body, selection, runs)
    : respond(res, messages, selection));
}

async function overridesChoice(catalog: CatalogModel['overrides'] | undefined): Promise<{ overrides?: ModelOverrides }> {
  const overrides = await resolveOverrides(catalog);

  return overrides ? { overrides } : {};
}

function summaryChoice(settings: ModelSettings): { summary?: SummaryModel } {
  const summary = summaryModel(settings);

  return summary ? { summary } : {};
}

export async function routeMeta(
  res: ServerResponse,
  options: { title: string; learningEnabled: boolean; modelSettings?: ModelSettingsStore },
): Promise<void> {
  // Metadata is available during setup. Invalid saved choices still need repair.
  const settings = await options.modelSettings?.current().catch((error: unknown) => {
    if (error instanceof NoAvailableProviders) return undefined;

    throw error;
  });

  const selected = settings?.models.find((entry) => entry.key === settings.chat.key);

  res.writeHead(200, { 'Content-Type': 'application/json; charset=utf-8' });
  res.end(
    JSON.stringify({
      // Each chat may choose its own model, so this names only the default.
      title:
        settings && selected
          ? `Default: ${formatWebTitle(selected.model, settings.chat.effort)}${selected.key !== selected.model ? ` · ${selected.key.slice(selected.provider.length + 1)}` : ''}`
          : options.title,
      capabilities: { learning: options.learningEnabled },
    }),
  );
}

/** Check each submitted file, including previous turns sent again by the browser. */
function validateChatFiles(messages: unknown[], inputs: readonly ModelInput[]): string | undefined {
  for (const message of messages) {
    if (
      !message ||
      typeof message !== 'object' ||
      !('parts' in message) ||
      !Array.isArray(message.parts)
    )
      continue;

    for (const part of message.parts) {
      if (!part || typeof part !== 'object' || part.type !== 'file') continue;

      const mediaType = part.mediaType;
      const input: ModelInput | undefined =
        typeof mediaType === 'string'
          ? mediaType.startsWith('image/')
            ? 'vision'
            : mediaType.startsWith('audio/')
              ? 'audio'
              : mediaType.startsWith('video/')
                ? 'video'
                : mediaType === 'application/pdf'
                  ? 'pdf'
                  : undefined
          : undefined;

      if (!input || !inputs.includes(input))
        return `selected model does not support ${String(mediaType)} files`;

      // Files are embedded in the UI-message history and never fetched from arbitrary URLs.
      if (
        typeof part.url !== 'string' ||
        !part.url.startsWith(`data:${mediaType};base64,`) ||
        !/^[A-Za-z0-9+/]*={0,2}$/.test(part.url.slice(part.url.indexOf(',') + 1))
      ) {
        return 'files must be base64 data URLs matching their media type';
      }

      if (part.url.length - part.url.indexOf(',') - 1 > Math.ceil((20 * 1024 * 1024 * 4) / 3) + 4) {
        return 'files must be 20 MB or smaller';
      }
    }
  }

  return undefined;
}
