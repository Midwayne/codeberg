import { renderToStaticMarkup } from 'react-dom/server';
import type { UIMessage } from 'ai';
import { expect, it } from 'vitest';

import { WorkingStatus } from './working-status';

const question: UIMessage = { id: 'question', role: 'user', parts: [{ type: 'text', text: 'Where is chunking?' }] };

it('shows only the brain while waiting and hides it once response text is visible', () => {
  const submitted = renderToStaticMarkup(<WorkingStatus status="submitted" messages={[question]} />);
  const writing: UIMessage[] = [{ id: 'answer', role: 'assistant', parts: [{ type: 'text', text: 'Hello', state: 'streaming' }] }];

  expect(submitted).toContain('role="status"');
  expect(submitted).toContain('class="sr-only">Working…');
  expect(submitted).toContain('data-phase="thinking"');
  expect(submitted).toContain('working-brain');
  expect(submitted).not.toContain('working-loader');
  expect(submitted).not.toContain('working-label');

  const response = renderToStaticMarkup(<WorkingStatus status="streaming" messages={writing} />);

  expect(response).toBe('');
  expect(renderToStaticMarkup(<WorkingStatus status="ready" messages={writing} />)).toBe('');
});

it('names the running tool and keeps the loader while steering', () => {
  const messages: UIMessage[] = [question, { id: 'answer', role: 'assistant', parts: [
    { type: 'dynamic-tool', toolName: 'grep', toolCallId: 'search', state: 'input-available', input: {} },
  ] }];

  const streaming = renderToStaticMarkup(<WorkingStatus status="streaming" messages={messages} />);

  expect(streaming).toContain('data-phase="tool"');
  expect(streaming).toContain('Searching the code…');
  expect(streaming).toContain('data-loader="cube"');
  expect(streaming).not.toContain('working-brain');
  expect(renderToStaticMarkup(<WorkingStatus status="ready" messages={messages} steering />)).toContain('class="working-loader"');
});

it('shows the brain before the first text delta and the loader again when a tool follows response text', () => {
  const messages: UIMessage[] = [{ id: 'answer', role: 'assistant', parts: [{ type: 'text', text: '', state: 'streaming' }] }];

  expect(renderToStaticMarkup(<WorkingStatus status="streaming" messages={messages} />)).toContain('working-brain');

  messages[0]!.parts = [
    { type: 'text', text: 'Checking the source now.', state: 'done' },
    { type: 'dynamic-tool', toolName: 'read_file', toolCallId: 'read', state: 'input-available', input: {} },
  ];

  expect(renderToStaticMarkup(<WorkingStatus status="streaming" messages={messages} />)).toContain('Reading files…');
});

it('shows the brain without words while the model reasons', () => {
  const messages: UIMessage[] = [{ id: 'answer', role: 'assistant', parts: [
    { type: 'reasoning', text: 'Checking the source.', state: 'streaming' },
  ] }];

  const html = renderToStaticMarkup(<WorkingStatus status="streaming" messages={messages} />);

  expect(html).toContain('data-phase="thinking"');
  expect(html).toContain('working-brain');
  expect(html).not.toContain('working-label');
});

it('sweeps a tool label with a transform-driven shine overlay instead of repainting the text', () => {
  const messages: UIMessage[] = [question, { id: 'answer', role: 'assistant', parts: [
    { type: 'dynamic-tool', toolName: 'grep', toolCallId: 'search', state: 'input-available', input: {} },
  ] }];

  const html = renderToStaticMarkup(<WorkingStatus status="streaming" messages={messages} />);

  expect(html).toContain('class="working-label-text">Searching the code…');
  expect(html).toContain('class="working-shine"><span class="working-shine-text">Searching the code…');
});

it('keeps the working status through gaps after earlier response text while the turn is still streaming', () => {
  const intro = { type: 'text' as const, text: 'Checking the source now.', state: 'done' as const };
  const finishedTool = {
    type: 'dynamic-tool' as const, toolName: 'grep', toolCallId: 'search', state: 'output-available' as const, input: {}, output: 'hit',
  };

  const gaps: UIMessage['parts'][] = [
    [intro, finishedTool],
    [intro, { type: 'reasoning', text: 'Weighing the hits.', state: 'done' }],
    [intro, finishedTool, { type: 'step-start' }],
  ];

  for (const parts of gaps) {
    const messages: UIMessage[] = [question, { id: 'answer', role: 'assistant', parts }];

    expect(renderToStaticMarkup(<WorkingStatus status="streaming" messages={messages} />)).toContain('role="status"');
  }
});

it('hides the loader again once new response text follows a tool', () => {
  const messages: UIMessage[] = [question, { id: 'answer', role: 'assistant', parts: [
    { type: 'dynamic-tool', toolName: 'grep', toolCallId: 'search', state: 'output-available', input: {}, output: 'hit' },
    { type: 'text', text: 'Chunking lives in core/src.', state: 'streaming' },
  ] }];

  expect(renderToStaticMarkup(<WorkingStatus status="streaming" messages={messages} />)).toBe('');
});
