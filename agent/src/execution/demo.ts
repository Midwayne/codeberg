import { demoModel } from '../providers/demo/model.js';

export async function streamDemo(
  prompt: string,
  signal: AbortSignal,
  emit: (data: unknown) => Promise<void>,
): Promise<void> {
  const { stream } = await demoModel('agent').doStream({
    prompt: [{ role: 'user', content: [{ type: 'text', text: prompt }] }],
    abortSignal: signal,
    tools: [{ type: 'function', name: 'grep', inputSchema: { type: 'object' } }],
  });

  const reader = stream.getReader();

  try {
    while (!signal.aborted) {
      const { value, done } = await reader.read();
      if (done || signal.aborted) return;

      if (value.type === 'error') throw new Error('demo_failure');

      await emit(value);
    }
  } finally {
    reader.releaseLock();
  }
}
