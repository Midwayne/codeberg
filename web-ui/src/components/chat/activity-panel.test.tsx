import { renderToStaticMarkup } from 'react-dom/server';
import type { UIMessage } from 'ai';
import { expect, it } from 'vitest';

import { ActivityPanel } from './activity-panel';
import { ActivitySelectionContext } from './activity-selection';

const question: UIMessage = { id: 'q', role: 'user', parts: [{ type: 'text', text: 'Where is chunking?' }] };

const answer = {
  id: 'a',
  role: 'assistant',
  parts: [
    { type: 'text', text: 'First' },
    { type: 'reasoning', text: 'Thinking first' },
    { type: 'dynamic-tool', toolCallId: 'g', toolName: 'grep', state: 'output-available', input: { pattern: 'x' }, output: [] },
    { type: 'text', text: 'Last' },
    { type: 'reasoning', text: 'Thinking again' },
    { type: 'dynamic-tool', toolCallId: 'l', toolName: 'glob', state: 'output-available', input: { pattern: '*' }, output: [] },
  ],
} as UIMessage;

function renderPanel(openKey: string | null, messages: UIMessage[] = [question, answer]): string {
  const selection = { panelId: 'panel', openKey, toggle: () => {}, close: () => {} };

  return renderToStaticMarkup(
    <ActivitySelectionContext.Provider value={selection}>
      <ActivityPanel messages={messages} />
    </ActivitySelectionContext.Provider>,
  );
}

it('stays closed until a reply is selected, and for a reply that no longer exists', () => {
  expect(renderPanel(null)).toBe('');
  expect(renderPanel('gone')).toBe('');
});

it('lists the selected reply\'s reasoning and tool calls in order, without its prose, under the question', () => {
  const html = renderPanel('a');

  expect(html).toContain('id="panel"');
  expect(html).toContain('2 tool calls · 2 reasoning traces');
  expect(html).toContain('“Where is chunking?”');
  expect(html.match(/<li/g)).toHaveLength(4);

  expect(html.indexOf('Thinking first')).toBeLessThan(html.indexOf('0 grep match'));
  expect(html.indexOf('0 grep match')).toBeLessThan(html.indexOf('Thinking again'));
  expect(html.indexOf('Thinking again')).toBeLessThan(html.indexOf('0 glob results'));

  expect(html).not.toContain('First');
  expect(html).not.toContain('Last');
});

it('quotes the question the user asked, not a scheduled follow-up stored as a user turn', () => {
  const followUp = {
    id: 'wake', role: 'user', metadata: { codeberg: { kind: 'scheduled-follow-up', scheduleId: 's' } },
    parts: [{ type: 'text', text: 'Inspect the background scan.' }],
  } as UIMessage;

  const html = renderPanel('a', [question, followUp, answer]);

  expect(html).toContain('“Where is chunking?”');
  expect(html).not.toContain('Inspect the background scan.');
});

it('marks each step on the timeline as reasoning, running, failed, or done', () => {
  const reply = {
    id: 'r', role: 'assistant', parts: [
      { type: 'reasoning', text: 'Plan' },
      { type: 'dynamic-tool', toolCallId: 'run', toolName: 'grep', state: 'input-available', input: { pattern: 'x' } },
      { type: 'dynamic-tool', toolCallId: 'bad', toolName: 'glob', state: 'output-error', input: {}, errorText: 'boom' },
      { type: 'dynamic-tool', toolCallId: 'ok', toolName: 'glob', state: 'output-available', input: {}, output: [] },
    ],
  } as UIMessage;

  const statuses = [...renderPanel('r', [question, reply]).matchAll(/<li[^>]*data-status="(\w+)"/g)].map((match) => match[1]);

  expect(statuses).toEqual(['thought', 'running', 'error', 'done']);
});
