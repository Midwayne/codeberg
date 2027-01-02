import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import type { UIMessage } from 'ai';
import { canvasAnchor, canvasEditing } from './conversation';
import { MessageList } from '@/features/chat/messages/message-list';
import { ProjectApiContext } from '@/features/projects/project-api';

function transcript(messages: UIMessage[], sessionId = 'current-chat') {
  return renderToStaticMarkup(
    <ProjectApiContext.Provider value={{ project: { id: 'demo', name: 'Demo', roots: [] }, fetch, ready: true }}>
      <MessageList messages={messages} sessionId={sessionId} learningEnabled={false} busy={true} onRegenerate={() => {}} />
    </ProjectApiContext.Provider>,
  );
}

const drawing = (id: string, tool = 'canvas_add'): UIMessage => ({ id, role: 'assistant', parts: [
  { type: 'dynamic-tool', toolName: tool, toolCallId: id, state: 'output-available', input: {},
    output: { kind: 'canvas', chatId: 'parent-chat', url: 'https://untrusted.example/canvas', revision: 1 } },
  { type: 'text', text: 'Here is the request flow.' },
] });

it('links one canvas card to a new tab instead of embedding the editor, scoped to the current chat', () => {
  const messages = [drawing('first'), drawing('edit', 'canvas_update')];
  expect(canvasAnchor(messages)).toBe('first');
  const html = transcript(messages);
  expect(html).not.toContain('<iframe');
  expect(html.match(/>Open canvas</g)).toHaveLength(1);
  expect(html).toContain('href="/canvas?chat=current-chat&amp;project=demo"');
  expect(html).toContain('target="_blank"');
  expect(html).not.toContain('embedded=1');
  expect(html).not.toContain('untrusted.example');
  expect(html).not.toContain('parent-chat');
  expect(html).not.toContain('tool call');
  expect(html).not.toContain('canvas_add');
  expect(html).not.toContain('Show canvas');
  expect(html).not.toContain('<select');
});

it('keeps the canvas card anchored while later agent edits stream and finish', () => {
  const messages = [drawing('first'), drawing('edit', 'canvas_update')];
  const edit = messages[1]!.parts[0] as { state: string };
  edit.state = 'input-available';

  expect(canvasAnchor(messages)).toBe('first');
  expect(canvasEditing(messages)).toBe(true);
  expect(transcript(messages)).toContain('Agent is editing');

  edit.state = 'output-available';

  expect(canvasAnchor(messages)).toBe('first');
  expect(canvasEditing(messages)).toBe(false);
  expect(transcript(messages).match(/>Open canvas</g)).toHaveLength(1);
});

it('does not show editing feedback for read tools or old interrupted turns', () => {
  const pending = drawing('pending');
  (pending.parts[0] as { state: string }).state = 'input-streaming';

  expect(canvasEditing([pending])).toBe(true);
  expect(canvasEditing([pending, { id: 'user', role: 'user', parts: [] }])).toBe(false);

  const read = drawing('read', 'canvas_get');
  (read.parts[0] as { state: string }).state = 'input-available';

  expect(canvasEditing([read])).toBe(false);
});

it('leaves unused chats alone and keeps tool failures visible', () => {
  expect(transcript([{ id: 'plain', role: 'assistant', parts: [{ type: 'text', text: 'Hello' }] }])).not.toContain('Open canvas');
  const failed = drawing('failure');
  (failed.parts[0] as { output: unknown }).output = { error: 'Canvas is disabled.' };
  const html = transcript([failed]);
  expect(html).not.toContain('Open canvas');
  expect(html).toContain('Canvas is disabled.');
});

it('shows revision conflicts as neutral feedback and keeps terminal failures visible', () => {
  const failed = drawing('conflict');
  const part = failed.parts[0] as { output: unknown };
  part.output = { error: 'Canvas changed before this edit could be saved.',
    code: 'CANVAS_REVISION_CONFLICT', retryable: true };
  const html = transcript([failed]);

  expect(html).toContain('Canvas changed before this edit could be saved.');
  expect(html).not.toContain('text-destructive');
  expect(html).not.toContain('expected 1');
  expect(html).not.toContain('Open canvas');
  expect(transcript([failed, drawing('recovered')]).match(/>Open canvas</g)).toHaveLength(1);

  part.output = { error: 'Canvas kept changing. Your saved edits are preserved.',
    code: 'CANVAS_REVISION_CONFLICT', retryable: false };
  expect(transcript([failed])).toContain('text-destructive');
});
