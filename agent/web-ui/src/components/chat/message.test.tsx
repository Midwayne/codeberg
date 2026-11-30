import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { UIMessage } from 'ai';

import { Message } from './message';

it('shows scheduled continuations as neutral markers with collapsed task details and no user actions', () => {
  const message: UIMessage = {
    id: 'wake-0', role: 'user', metadata: { codeberg: { kind: 'scheduled-follow-up', scheduleId: 'wake' } },
    parts: [{ type: 'text', text: 'Inspect the existing background scan. Do not start it again.' }],
  };
  const html = renderToStaticMarkup(<Message message={message} onBranch={() => undefined} />);

  expect(html).toContain('data-message-id="wake-0"');

  // The marker itself is the collapsed toggle: one summary names the event and its details.
  const summary = /<details[^>]*>\s*<summary[^>]*>([\s\S]*?)<\/summary>/.exec(html)?.[1] ?? '';
  expect(summary).toContain('Resuming scheduled task…');
  expect(summary).toContain('Task details');

  expect(html).toContain(message.parts[0]!.type === 'text' ? message.parts[0]!.text : '');
  expect(html).not.toMatch(/<details[^>]*\bopen(?:=|\s|>)/);
  expect(html).not.toContain('user-bubble');
  expect(html).not.toContain('items-end');
  expect(html).not.toContain('Branch from here');
});

it('keeps human-authored messages as user bubbles even when they mention resuming', () => {
  const message: UIMessage = { id: 'human', role: 'user', parts: [{ type: 'text', text: 'Resuming scheduled task…' }] };
  const html = renderToStaticMarkup(<Message message={message} onBranch={() => undefined} />);

  expect(html).toContain('user-bubble');
  expect(html).toContain('items-end');
  expect(html).toContain('Branch from here');
  expect(html).not.toContain('Task details');
});

it('wraps unbroken user text inside its bubble while preserving the full text and newlines', () => {
  const token = 'a'.repeat(2000);
  const text = `Payload:\n${token}\nhttps://example.com/${token}`;
  const message: UIMessage = { id: 'long-prompt', role: 'user', parts: [{ type: 'text', text }] };

  const html = renderToStaticMarkup(<Message message={message} />);

  expect(html).toContain(text);
  expect(html).toMatch(/class="[^"]*whitespace-pre-wrap[^"]*\[overflow-wrap:anywhere\][^"]*"/);
  expect(html).not.toContain('truncate');
});

describe('assistant activity group', () => {
  it('shows multimodal user attachments alongside text without exposing encoded bytes', () => {
    const message = { id: 'u', role: 'user', parts: [
      { type: 'text', text: 'Inspect this' },
      { type: 'file', filename: 'picture.png', mediaType: 'image/png', url: 'data:image/png;base64,AQID' },
      { type: 'file', filename: 'report.pdf', mediaType: 'application/pdf', url: 'data:application/pdf;base64,AQID' },
    ] } as UIMessage;
    const html = renderToStaticMarkup(<Message message={message} />);
    expect(html).toContain('Inspect this');
    expect(html).toContain('alt="picture.png"');
    expect(html).toContain('report.pdf');
    expect(html).not.toContain('data:application/pdf;base64,AQID');
  });
  it('uses a compact feedback dropdown with full wording only when learning is enabled', () => {
    const message = { id: 'answer', role: 'assistant', parts: [{ type: 'text', text: 'Done.' }] } as UIMessage;
    const html = renderToStaticMarkup(<Message message={message} conversationId="chat" learningEnabled />);
    expect(html).toContain('aria-label="Rate this answer"');
    expect(html).toContain('<select');
    expect(html).toMatch(/<option value="not_useful"[^>]*>Not useful<\/option>/);
    expect(html).toMatch(/<option value="partially_useful"[^>]*>Partially useful<\/option>/);
    expect(html).toMatch(/<option value="mostly_correct"[^>]*>Mostly correct<\/option>/);
    expect(html).toMatch(/<option value="solved"[^>]*>Solved<\/option>/);
    expect(html).not.toContain('Updating knowledge base');
    expect(renderToStaticMarkup(<Message message={message} conversationId="chat" learningEnabled={false} />)).not.toContain('Rate this answer');
  });
  it('folds reasoning and tools into one chip where they ran, leaving their details for the side panel', () => {
    const message = {
      id: 'assistant-1',
      role: 'assistant',
      parts: [
        { type: 'text', text: 'First' },
        { type: 'reasoning', text: 'Thinking first' },
        { type: 'dynamic-tool', toolCallId: 'a', toolName: 'grep', state: 'output-available', input: { pattern: 'x' }, output: [] },
        { type: 'text', text: 'Last' },
        { type: 'dynamic-tool', toolCallId: 'b', toolName: 'glob', state: 'input-available', input: { pattern: '*' } },
      ],
    } as UIMessage;

    const html = renderToStaticMarkup(<Message message={message} />);

    expect(html).toContain('2 tool calls · 1 reasoning trace');
    expect(html).toContain('· Running…');
    expect(html).toContain('aria-expanded="false"');
    expect(html.indexOf('First')).toBeLessThan(html.indexOf('2 tool calls'));
    expect(html.indexOf('2 tool calls')).toBeLessThan(html.indexOf('Last'));

    expect(html).not.toContain('Thinking first');
    expect(html).not.toContain('0 grep match');
    expect(html).not.toContain('<details');
  });

  it('summarizes reasoning even when no tools were called', () => {
    const message = { id: 'thinking', role: 'assistant', parts: [
      { type: 'reasoning', text: 'Step one' },
      { type: 'reasoning', text: 'Step two' },
    ] } as UIMessage;

    const html = renderToStaticMarkup(<Message message={message} />);

    expect(html).toContain('2 reasoning traces');
    expect(html).not.toContain('Running…');
  });

  it('does not add an empty chip to text-only or user messages', () => {
    for (const role of ['assistant', 'user'] as const) {
      const message = { id: role, role, parts: [{ type: 'text', text: 'Hello' }] } as UIMessage;
      expect(renderToStaticMarkup(<Message message={message} />)).not.toContain('aria-expanded');
    }
  });
});
