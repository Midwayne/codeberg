import type { UIMessage } from 'ai';
import { describe, expect, it } from 'vitest';

import { formatElapsed, toolLabel, workingPhase } from './working-phase';

describe('working phase', () => {
  it('is thinking before the reply starts and while the model reasons', () => {
    const reasoning: UIMessage[] = [{ id: 'answer', role: 'assistant', parts: [
      { type: 'reasoning', text: 'Checking the source.', state: 'streaming' },
    ] }];

    expect(workingPhase([])).toEqual({ kind: 'thinking' });
    expect(workingPhase(reasoning)).toEqual({ kind: 'thinking' });
  });

  it('falls back to a generic label for unknown tools', () => {
    expect(toolLabel('find_symbol')).toBe('Locating a symbol');
    expect(toolLabel('custom_mcp_tool')).toBe('Using a tool');
  });

  it('reviews the results once a tool has finished instead of returning to thinking', () => {
    const messages: UIMessage[] = [{ id: 'answer', role: 'assistant', parts: [
      { type: 'dynamic-tool', toolName: 'grep', toolCallId: 'search', state: 'output-available', input: {}, output: '' },
    ] }];

    expect(workingPhase(messages)).toEqual({ kind: 'tool', label: 'Reviewing the results' });
  });

  it('keeps reviewing the results when the next step has opened but not yet produced a part', () => {
    const messages: UIMessage[] = [{ id: 'answer', role: 'assistant', parts: [
      { type: 'dynamic-tool', toolName: 'grep', toolCallId: 'search', state: 'output-available', input: {}, output: '' },
      { type: 'step-start' },
    ] }];

    expect(workingPhase(messages)).toEqual({ kind: 'tool', label: 'Reviewing the results' });
  });

  it('reads static tool part names', () => {
    const messages = [{ id: 'answer', role: 'assistant', parts: [
      { type: 'tool-git_log', toolCallId: 'log', state: 'input-streaming', input: {} },
    ] }] as UIMessage[];

    expect(workingPhase(messages)).toEqual({ kind: 'tool', label: 'Reading history' });
  });
});

describe('elapsed time', () => {
  it('stays hidden for quick turns and then shows seconds and minutes', () => {
    expect(formatElapsed(2)).toBe('');
    expect(formatElapsed(12)).toBe('12s');
    expect(formatElapsed(65)).toBe('1m 05s');
  });
});
