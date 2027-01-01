import { createAgentUIStream, type ToolLoopAgent, type ToolSet, type UIMessage, type UIMessageChunk } from 'ai';

export interface StepUsageEvent {
  model: { provider: string; modelId: string };
  usage: {
    inputTokens?: number;
    outputTokens?: number;
    inputTokenDetails: { cacheReadTokens?: number; cacheWriteTokens?: number };
  };
}

export async function streamTurn<Tools extends ToolSet>(
  agent: ToolLoopAgent<never, Tools>,
  messages: UIMessage[],
  signal: AbortSignal,
  emit: (chunk: UIMessageChunk) => Promise<void>,
  onStepEnd?: (step: StepUsageEvent) => Promise<void> | void,
): Promise<void> {
  const generation = new AbortController();
  const stream = await createAgentUIStream({
    agent,
    uiMessages: messages,
    abortSignal: AbortSignal.any([signal, generation.signal]),
    onError: () => 'generation_failed',
    onStepEnd: onStepEnd ? (step) => onStepEnd(step as StepUsageEvent) : undefined,
  });

  const reader = stream.getReader();

  try {
    while (!signal.aborted) {
      const { value, done } = await reader.read();
      if (signal.aborted) return;

      if (done || value.type === 'error') throw new Error('generation_failed');

      await emit(value);

      if (value.type === 'finish') return;
    }
  } catch (error) {
    generation.abort(error);
    throw error;
  } finally {
    await reader.cancel().catch(() => undefined);
    reader.releaseLock();
  }
}
