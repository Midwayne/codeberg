import { isLoopFinished, isStepCount, ToolLoopAgent, type LanguageModel, type ToolSet } from 'ai';

import type { ReasoningEffort } from '../../types.js';
import { totalTokens } from '../../history-tokens.js';
import { fitStudyContext } from './context.js';
import { STUDY_START, STUDY_SYSTEM, WRITE_NOTES } from './prompt.js';
import type { CodebaseStudyResult, CodebaseStudyRuntime } from './types.js';

/** Output tokens one study may spend exploring before it must write its notes. */
export const DEFAULT_STUDY_TOKENS = 16_384;

/** Hard stop on exploration steps, so a model that writes little still finishes. */
const MAX_STEPS = 40;

/** Each tool result is cut to this, so a study's context stays bounded. */
const TOOL_OUTPUT_CHARS = 8_000;

const NOTES_TOKENS = 8_000;

/** Exploring stops once the transcript fills this share of the model's window (or of the room left for it). */
const EXPLORE_SHARE = 0.6;

/** Room for the system prompt and the estimate's error. */
const MARGIN_TOKENS = 2_000;

/** Window assumed when the learning model's is unknown. */
const DEFAULT_WINDOW = 128_000;

export interface StudyModel {
  model: LanguageModel;
  spec: string;
  reasoning?: ReasoningEffort;
  /** The model's usable context window, in tokens. */
  contextWindow?: number;
}

export interface StudyRuntimeOptions {
  model: () => Promise<StudyModel | undefined>;
  /** Read-only tools over the project's code. */
  tools: () => Promise<ToolSet>;
  /** Output-token budget for exploring. */
  budget?: number;
}

export function createCodebaseStudyRuntime(options: StudyRuntimeOptions): CodebaseStudyRuntime {
  return {
    study: async (signal) => {
      const chosen = await options.model();
      if (!chosen) throw new Error('Choose a learning model under Models to study the codebase.');

      const tools = boundedTools(await options.tools());

      return runStudy(chosen, tools, options.budget ?? DEFAULT_STUDY_TOKENS, signal);
    },
  };
}

async function runStudy(chosen: StudyModel, tools: ToolSet, budget: number, signal: AbortSignal): Promise<CodebaseStudyResult> {
  const window = chosen.contextWindow ?? DEFAULT_WINDOW;

  // Leave room for the notes; older tool results give way first.
  const fit = Math.max(4_000, window - NOTES_TOKENS - MARGIN_TOKENS);

  // Stop exploring before fitting would start discarding much of what was read.
  const explore = Math.min(window * EXPLORE_SHARE, fit * 0.8);

  const agent = new ToolLoopAgent({
    model: chosen.model,
    instructions: STUDY_SYSTEM,
    tools,
    stopWhen: [isLoopFinished(), isStepCount(MAX_STEPS + 1)],
    ...(chosen.reasoning && chosen.reasoning !== 'max' ? { reasoning: chosen.reasoning } : {}),
    // Budget forcing: once exploring has spent the budget, filled the window, or neared the step cap, write the notes.
    prepareStep: ({ steps, stepNumber, messages }) => {
      const full = totalTokens(messages) >= explore;
      if (outputTokens(steps) < budget && stepNumber < MAX_STEPS && !full) return { messages: fitStudyContext(messages, fit) };

      return { toolChoice: 'none' as const, maxOutputTokens: NOTES_TOKENS,
        messages: fitStudyContext([...messages, { role: 'user' as const, content: WRITE_NOTES }], fit) };
    },
  });

  const result = await agent.generate({ prompt: STUDY_START, abortSignal: signal });
  const notes = result.text.trim();
  if (!notes) throw new Error('The study finished without notes.');

  return { notes, files: filesRead(result.steps), outputTokens: outputTokens(result.steps), model: chosen.spec };
}

type Steps = ReadonlyArray<{
  usage?: { outputTokens?: number | undefined };
  toolCalls?: ReadonlyArray<{ input?: unknown }>;
}>;

function outputTokens(steps: Steps): number {
  return steps.reduce((total, step) => total + (step.usage?.outputTokens ?? 0), 0);
}

/** Distinct `path` arguments the study passed to its tools, in order, at most 60. */
export function filesRead(steps: Steps): string[] {
  const paths = steps.flatMap((step) => (step.toolCalls ?? []).map((call) => (call.input as { path?: unknown } | undefined)?.path));

  return [...new Set(paths.filter((path): path is string => typeof path === 'string' && path.length > 0))].slice(0, 60);
}

/** The same tools, with each result cut to TOOL_OUTPUT_CHARS. */
function boundedTools(tools: ToolSet): ToolSet {
  return Object.fromEntries(Object.entries(tools).map(([name, tool]) => {
    const execute = tool.execute as ((input: unknown, options: unknown) => Promise<unknown>) | undefined;
    if (!execute) return [name, tool];

    const bounded = async (input: unknown, options: unknown) => clip(await execute.call(tool, input, options));

    return [name, { ...tool, execute: bounded }];
  }));
}

function clip(output: unknown): unknown {
  const text = typeof output === 'string' ? output : JSON.stringify(output) ?? '';
  if (text.length <= TOOL_OUTPUT_CHARS) return output;

  return `${text.slice(0, TOOL_OUTPUT_CHARS)}\n[cut at ${TOOL_OUTPUT_CHARS} characters; read a narrower range]`;
}
