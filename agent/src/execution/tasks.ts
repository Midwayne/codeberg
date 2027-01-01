import { wrapLanguageModel, type LanguageModel } from 'ai';

import { fromAiSdk } from '../core/generator.js';
import { CHAT_TITLE_SYSTEM } from '../core/prompts/chat-title.js';
import { titleFromReply, titleTranscript } from '../core/title.js';
import type { ModelPricing } from '../core/usage.js';
import { demoModel } from '../providers/demo/model.js';
import { defaultProviders } from '../providers/index.js';
import { THEME_SYSTEM_PROMPT, themePrompt } from '../web/themes/prompt.js';
import { themeFromReply } from '../web/themes/request.js';
import type { AuxiliaryTask, UsageMetric } from './types.js';
import { buildUsageMetric } from './usage.js';

const TITLE_TRANSCRIPT_CHARS = 1_200;
const TITLE_OUTPUT_TOKENS = 256;
const THEME_OUTPUT_TOKENS = 8_192;

export interface TaskCallbacks {
  emit: (data: unknown) => Promise<void>;
  onUsage: (metric: UsageMetric) => Promise<void>;
}

/** Runs auxiliary model tasks (title, theme, generate) over the execution stdio channel. */
export async function executeTask(
  task: AuxiliaryTask,
  signal: AbortSignal,
  callbacks: TaskCallbacks,
): Promise<void> {
  if (task.kind === 'title') {
    await runTitleTask(task, signal, callbacks);

    return;
  }

  if (task.kind === 'theme') {
    await runThemeTask(task, signal, callbacks);

    return;
  }

  await runGenerateTask(task, signal, callbacks);
}

function resolveTaskModel(
  spec: string | undefined,
  key: string | undefined,
  rates: ModelPricing | undefined,
  onUsage: (metric: UsageMetric) => Promise<void>,
): { model: LanguageModel; modelSpec: string } {
  const isDemo = process.env.CODEBERG_DEMO_AGENT === '1';
  const modelSpec = spec ?? (isDemo ? 'demo:agent' : '');

  if (!modelSpec) throw new Error('Choose a model before running this task.');

  const base = isDemo ? demoModel('agent') : defaultProviders().resolve(modelSpec);
  const tracked = wrapTaskUsage(base, modelSpec, key, rates, onUsage);

  return { model: tracked, modelSpec };
}

function wrapTaskUsage(
  model: LanguageModel,
  modelSpec: string,
  key: string | undefined,
  rates: ModelPricing | undefined,
  onUsage: (metric: UsageMetric) => Promise<void>,
): LanguageModel {
  if (typeof model === 'string') return model;

  return wrapLanguageModel({
    model,
    middleware: {
      specificationVersion: 'v4',
      wrapGenerate: async ({ doGenerate }) => {
        const result = await doGenerate();
        const metric = buildUsageMetric(modelSpec, key, 'chat', result.usage, rates);
        await onUsage(metric);

        return result;
      },
    },
  });
}

async function runTitleTask(
  task: Extract<AuxiliaryTask, { kind: 'title' }>,
  signal: AbortSignal,
  callbacks: TaskCallbacks,
): Promise<void> {
  const chosen = task.selection?.summary ?? task.selection;
  const { model, modelSpec } = resolveTaskModel(chosen?.model, chosen?.key, task.selection?.pricing, callbacks.onUsage);
  const generator = fromAiSdk(model, 'provider-default', modelSpec);

  const raw = await generator.generate({
    system: CHAT_TITLE_SYSTEM,
    prompt: titleTranscript(task.messages).slice(0, TITLE_TRANSCRIPT_CHARS),
    maxOutputTokens: TITLE_OUTPUT_TOKENS,
    abortSignal: signal,
  });

  const title = titleFromReply(raw);
  await callbacks.emit({ type: 'data-task-result', data: { kind: 'title', title } });
  await callbacks.emit({ type: 'finish' });
}

async function runThemeTask(
  task: Extract<AuxiliaryTask, { kind: 'theme' }>,
  signal: AbortSignal,
  callbacks: TaskCallbacks,
): Promise<void> {
  const chosen = task.selection;
  const { model, modelSpec } = resolveTaskModel(chosen?.model, chosen?.key, chosen?.pricing, callbacks.onUsage);
  const generator = fromAiSdk(model, 'provider-default', modelSpec);

  const raw = await generator.generate({
    system: THEME_SYSTEM_PROMPT,
    prompt: themePrompt({ prompt: task.prompt, animated: task.animated !== false, base: task.base }),
    maxOutputTokens: THEME_OUTPUT_TOKENS,
    abortSignal: signal,
  });

  const theme = themeFromReply(raw);
  await callbacks.emit({ type: 'data-task-result', data: { kind: 'theme', theme } });
  await callbacks.emit({ type: 'finish' });
}

async function runGenerateTask(
  task: Extract<AuxiliaryTask, { kind: 'generate' }>,
  signal: AbortSignal,
  callbacks: TaskCallbacks,
): Promise<void> {
  const { model, modelSpec } = resolveTaskModel(task.model, undefined, undefined, callbacks.onUsage);
  const generator = fromAiSdk(model, task.reasoning ?? 'provider-default', modelSpec);

  const text = await generator.generate({
    system: task.system ?? '',
    prompt: task.prompt,
    ...(task.maxOutputTokens ? { maxOutputTokens: task.maxOutputTokens } : {}),
    abortSignal: signal,
  });

  await callbacks.emit({ type: 'data-task-result', data: { kind: 'generate', text } });
  await callbacks.emit({ type: 'finish' });
}
